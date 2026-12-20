"""Small verified storage trial. Keep the source, every output and each stopped partial."""
import argparse
import ctypes
import hashlib
import json
import os
from pathlib import Path
import random
import re
import shutil
import subprocess
import time
from compare import BASE, MiB, plain, manifest
import device_compare

EXE = Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "release/examples/device.exe"
POLICIES = (0, 1, 2, 4)
ROUNDS = 3


def volume(path):
    serial = ctypes.c_uint32()
    win = ctypes.WinDLL("kernel32", use_last_error=True)
    if not win.GetVolumeInformationW(str(path), None, 0, ctypes.byref(serial), None, None, None, 0):
        raise ctypes.WinError(ctypes.get_last_error())
    return serial.value, win.GetDriveTypeW(str(path))


def payload():
    rng = random.Random(73)
    return {f"part-{i:03}.bin": rng.randbytes(size)
            for i, size in enumerate([4096, 65536, MiB//2, MiB]*8)}


def large():
    return random.Random(331).randbytes(32*MiB)


def digest(data):
    return len(data), hashlib.sha256(data).hexdigest()


def runs():
    for i in range(ROUNDS):
        for n in POLICIES[i:] + POLICIES[:i]:
            yield f"mixed-{i}-{n}", n
        yield f"pause-{i}", 1


def check(folder, expected, block):
    files = list(plain(folder).iterdir())
    if len(files) != 1:
        raise ValueError(f"Unexpected file count in {folder.name}")
    path = plain(files[0])
    if folder.name.startswith("pause-"):
        if not path.is_file() or not path.name.endswith("-partial"):
            raise ValueError("Stopped job published unexpectedly")
        size = path.stat().st_size
        if size < 1 or size > len(block) or digest(path.read_bytes()) != digest(block[:size]):
            raise ValueError("Stopped partial does not match source bytes")
        return size
    if path.name != "mixed" or manifest(path) != expected:
        raise ValueError(f"SHA-256 or path mismatch in {folder.name}")
    return 0


def inspect_source(source, expected, block):
    if manifest(plain(source) / "mixed") != expected or digest(plain(source / "large.bin").read_bytes()) != digest(block):
        raise ValueError("Source changed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path, help="Existing drive root or local test directory")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--retry-empty", metavar="TRIAL",
                      help="Reuse an empty output folder after a preflight failure")
    mode.add_argument("--audit", metavar="TRIAL", help="Read-only check of a retained trial")
    mode.add_argument("--compare", metavar="TRIAL", help="Add a 25-run Shell and TeraCopy comparison to a completed USB trial")
    args = parser.parse_args()
    dest = plain(args.destination)
    # A drive root has no components to resolve. Windows can deny opening
    # the root handle even when a new child directory can be created.
    if not dest.is_absolute() or dest != Path(dest.anchor):
        dest = dest.resolve(strict=True)
    tag = args.audit or args.compare or args.retry_empty or f"Hikyaku-trial-{time.time_ns()}"
    if not re.fullmatch(r"Hikyaku-trial-[0-9]{12,}", tag):
        parser.error("Expected the generated trial name only")
    serial, kind = volume(Path(dest.anchor))
    source, out = BASE / tag, dest / tag
    data, block = payload(), large()
    expected = {name: digest(content) for name, content in data.items()}
    if not args.audit and not args.compare:
        if not EXE.is_file() or not dest.is_dir() or source == out:
            parser.error("Build the release device helper and choose a separate target folder")
        if shutil.disk_usage(dest).free < 512*MiB:
            parser.error("Less than 512 MiB free on the test volume")
        plain(BASE)
        if args.retry_empty:
            if not plain(out).is_dir() or any(out.iterdir()):
                parser.error("Only empty trial folders can be retried")
            plain(source)
            log_name = f"results-{time.time_ns()}.jsonl"
        else:
            if source.exists():
                parser.error("Trial name in use")
            out.mkdir()
            source.mkdir()
            (source / "mixed").mkdir()
            for name, content in data.items():
                with (source / "mixed" / name).open("xb") as f:
                    f.write(content)
            with (source / "large.bin").open("xb") as f:
                f.write(block)
            log_name = "results.jsonl"
        try:
            # Use the same handle-based normalization as the transfer engine.
            subprocess.run([EXE, plain(out), "--check"], check=True)
        except (OSError, subprocess.CalledProcessError) as error:
            parser.error(f"Cannot verify {out}. No transfers started. {error}")
        inspect_source(source, expected, block)
        print(tag, "drive type", kind, "helper SHA-256", digest(EXE.read_bytes())[1], flush=True)
        with (source / log_name).open("x", encoding="utf8", newline="\n") as log:
            for name, policy in runs():
                if volume(Path(dest.anchor)) != (serial, kind):
                    raise ValueError("Test volume changed")
                plain(out)
                row = json.loads(subprocess.check_output([EXE, out, name, str(policy)]))
                saved = check(out / name, expected, block)
                if saved != row.get("saved", 0) or (not saved and (row["files"] != len(data) or
                        row["bytes"] != sum(len(v) for v in data.values()))):
                    raise ValueError("Engine totals differ from independent results")
                print(json.dumps(row), file=log, flush=True)
                print(row, "SHA-256 OK", flush=True)
    folders = {p.name for p in plain(out).iterdir()}
    batches = {name for name in folders if re.fullmatch(r"compare-[0-9]{12,}", name)}
    if folders - batches != {name for name, _ in runs()}:
        raise ValueError("Unexpected or missing trial folders")
    inspect_source(source, expected, block)
    for name, _ in runs():
        check(out / name, expected, block)
    print(f"{ROUNDS*len(POLICIES)*len(data)} verified files, {ROUNDS} matching partials, all sources intact")
    sample = dict(list(data.items())[:12])
    hashes = {name: expected[name] for name in sample}
    if batches != {p.name for p in plain(source).glob("compare-*")} or len(batches) > 1:
        raise ValueError("Unexpected or missing comparison batch")
    for batch in batches:
        device_compare.audit(source / batch, out / batch, hashes)
    if args.compare:
        if batches or kind != 2 or dest != Path(dest.anchor):
            parser.error("Choose an existing removable trial without a comparison")
        def check_volume():
            if volume(dest) != (serial, kind):
                raise ValueError("Device changed")
            subprocess.run([EXE, plain(out), "--check"], check=True, stdout=subprocess.DEVNULL)
        device_compare.benchmark(source, out, sample, hashes, check_volume)


if __name__ == "__main__":
    main()
