"""Opt-in, copy-only cross-volume comparison. Keep all trial folders and logs.

Preparation, measurement and read-only auditing are separate commands. No
restart, cache purge, login, mounting, automatic retry or cleanup is performed.
"""
import argparse
import ctypes
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import time

from compare import (APPS, BASE, EXE, MiB, fixture, manifest, plain, portable,
                     process_cost, reference, teracopy)
from device_trial import volume

CASES = ("small", "mixed", "large")
MEDIA = {1: "network", 2: "removable", 3: "seek-penalty", 4: "solid-state", 5: "NVMe"}


def directory(path):
    if not path.is_absolute() or ".." in path.parts:
        raise ValueError("Select an absolute, existing folder without parent references")
    for part in (*reversed(path.parents), path):
        if not plain(part).is_dir():
            raise ValueError("Expected an ordinary directory")
    return path


def schedule(cache, engine):
    if cache == "post-restart":
        if engine not in APPS:
            raise ValueError("Choose one engine per post-restart trial")
        return [(1, engine)]
    if cache != "warm" or engine is not None:
        raise ValueError("Warm trials rotate all five modes")
    return [(i+1, app) for i in range(len(APPS)) for app in APPS[i:] + APPS[:i]]


def file_hash(path):
    with plain(path).open("rb") as data:
        return hashlib.file_digest(data, "sha256").hexdigest()


def preflight(src, expected):
    # Check names, sizes and link state without reading the payload on
    # post-restart runs. Hash the entire source again after measurement.
    found = {}
    stack = [src]
    while stack:
        for item in stack.pop().iterdir():
            meta = plain(item).lstat()
            key = str(item.relative_to(src))
            if stat.S_ISDIR(meta.st_mode):
                found[key] = None
                stack.append(item)
            elif stat.S_ISREG(meta.st_mode) and meta.st_nlink == 1:
                found[key] = meta.st_size
            else:
                raise ValueError("Unexpected link or file type in source tree")
    if found != {key: value[0] if value else None for key, value in expected.items()}:
        raise ValueError("Source layout changed. Keep this trial for inspection.")


def device(parent):
    serial, kind = volume(Path(parent.anchor))
    if not serial or kind not in (2, 3, 4):
        raise ValueError("Cannot identify the test volume")
    return [serial, kind]


def space(parent, size, runs, budget):
    amount = size * runs
    if amount > budget * MiB:
        raise ValueError(f"Requires {(amount + MiB - 1)//MiB} MiB of retained output")
    if shutil.disk_usage(parent).free < amount + 512 * MiB:
        raise ValueError("Insufficient free space on target")


def media(path):
    data = subprocess.check_output([EXE, "--storage", path])
    return MEDIA.get(int(data.rsplit(maxsplit=1)[-1]), "unknown")


def pair(parent, local, out, info):
    if info["volume"] != device(parent) or str(parent) != info["parent"]:
        raise ValueError("Destination folder or volume changed")
    for path in (local, out):
        ticket = plain(directory(path) / "ticket")
        if ticket.stat().st_size != 32 or ticket.read_bytes().hex() != info["ticket"]:
            raise ValueError("Trial identity changed")


def prepare(parent, case, cache, engine, budget):
    runs = schedule(cache, engine)
    expected = reference(case)
    size = sum(entry[0] for entry in expected.values() if entry)
    space(parent, size, len(runs), budget)
    if device(parent) == device(BASE) or shutil.disk_usage(BASE).free < size + 1024 * MiB:
        raise ValueError("Choose a second volume and allow space for the local input")
    tag = f"Hikyaku-matrix-{time.time_ns()}"
    local, out = BASE / tag, parent / tag
    ticket = os.urandom(32)
    info = dict(case=case, cache=cache, engine=engine, volume=device(parent), parent=str(parent),
                ticket=ticket.hex(), helper=file_hash(EXE), source_media=media(BASE),
                destination_media=media(parent), size=size)
    local.mkdir()
    print(tag, flush=True)
    src = local / "source" / case
    fixture(src, case)
    if manifest(src) != expected or device(parent) != info["volume"]:
        raise ValueError("Input or volume changed during preparation")
    out.mkdir()
    for path in (local, out):
        with (path / "ticket").open("xb") as f:
            f.write(ticket)
    with (local / "trial.json").open("x", encoding="utf8") as f:
        json.dump(info, f)
    print(len(runs), "copies planned,", size*len(runs), "bytes of retained payload")


def measure(app, local, src, dst, count):
    args = [src, dst, "0", "ask", "--matrix"]
    subprocess.run([EXE, "--check-empty", *args], check=True)
    if app.startswith("tera"):
        return teracopy(local / app, src, dst, app == "tera-verify", count, timeout=3600)
    start = time.perf_counter()
    with subprocess.Popen([EXE, app, *args], stdout=subprocess.PIPE) as proc:
        stdout, _ = proc.communicate()
        if proc.returncode:
            raise RuntimeError(f"{app} exited with {proc.returncode}")
        row = json.loads(stdout)
        row.update(wall=time.perf_counter()-start, **process_cost(proc))
        if app != "shell":
            row["conflict"] = "ask"
        return row


def trial(parent, tag, budget, audit):
    if not re.fullmatch(r"Hikyaku-matrix-[0-9]{12,}", tag):
        raise ValueError("Supply the generated trial name only")
    local, out = directory(BASE / tag), directory(parent / tag)
    plan = plain(local / "trial.json")
    info = json.loads(plan.read_text(encoding="utf8"))
    pair(parent, local, out, info)
    case, cache = info["case"], info["cache"]
    if case not in CASES:
        raise ValueError("Unknown workload")
    runs = schedule(cache, info["engine"])
    src = directory(local / "source" / case)
    expected = reference(case)  # Regenerated in memory. No input-file reads.
    size = sum(entry[0] for entry in expected.values() if entry)
    count = sum(entry is not None for entry in expected.values())
    names = {f"run-{i}-{app}" for i, app in runs}
    if {p.name for p in out.iterdir()} != {"ticket"} | (names if audit else set()):
        raise ValueError("Unexpected contents or an incomplete earlier run. Preserve this trial.")
    if not audit:
        space(parent, size, len(runs), budget)
        if file_hash(EXE) != info["helper"] or media(parent) != info["destination_media"]:
            raise ValueError("Helper or media changed")
        if cache == "post-restart":
            uptime = ctypes.WinDLL("kernel32").GetTickCount64
            uptime.restype = ctypes.c_uint64
            if plan.stat().st_mtime_ns + 60_000_000_000 >= time.time_ns() - uptime()*1_000_000:
                raise ValueError("Preparation needs to precede the estimated Windows boot by a minute")
        preflight(src, expected)
        for engine in sorted({app for _, app in runs if app.startswith("tera")}):
            portable(local / engine, engine == "tera-verify")
        with (local / "results.jsonl").open("x", encoding="utf8", newline="\n") as log:
            for i, app in runs:
                pair(parent, local, out, info)
                if cache == "warm" and manifest(src) != expected:
                    raise ValueError("Source changed")
                dst = out / f"run-{i}-{app}"
                dst.mkdir()
                row = measure(app, local, src, dst, count)
                pair(parent, local, out, info)
                check = time.perf_counter()
                validate(dst, case, expected)
                row.update(check_seconds=time.perf_counter()-check, workload=case, trial=i,
                           engine=app, bytes=size, files=count, cache=cache, helper=info["helper"],
                           source_media=info["source_media"], destination_media=info["destination_media"])
                print(json.dumps(row), file=log, flush=True)
                print(i, app, row["seconds"], "s SHA-256 matched", flush=True)
    else:
        for name in sorted(names):
            pair(parent, local, out, info)
            validate(out / name, case, expected)
    if manifest(src) != expected or {p.name for p in out.iterdir()} != names | {"ticket"}:
        raise ValueError("Unexpected final input or run set")
    print(len(runs)*count, "outputs matched. Retain all files for the later audit.")


def validate(dst, case, expected):
    if list(directory(dst).iterdir()) != [dst / case] or manifest(dst / case) != expected:
        raise ValueError(f"File set, size or SHA-256 mismatch in {dst.name}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("parent", type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--prepare", choices=CASES)
    mode.add_argument("--run", metavar="TRIAL")
    mode.add_argument("--audit", metavar="TRIAL")
    parser.add_argument("--cache", choices=["warm", "post-restart"], default="warm")
    parser.add_argument("--engine", choices=APPS)
    parser.add_argument("--budget-mib", type=int, default=0, help="Maximum retained transfer payload")
    args = parser.parse_args()
    directory(BASE)
    directory(args.parent)
    if args.prepare:
        prepare(args.parent, args.prepare, args.cache, args.engine, args.budget_mib)
    else:
        trial(args.parent, args.run or args.audit, args.budget_mib, bool(args.audit))
