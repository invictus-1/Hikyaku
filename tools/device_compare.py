"""One balanced, copy-only comparison inside an existing removable-device trial."""
import json
from pathlib import Path
import shutil
import subprocess
import time

from compare import APPS, EXE, MiB, manifest, plain, portable, process_cost, teracopy


def schedule():
    for i in range(len(APPS)):
        for engine in APPS[i:] + APPS[:i]:
            yield i + 1, engine, f"run-{i+1}-{engine}"


def validate_copy(folder, expected):
    sample = folder / "sample"
    if list(plain(folder).iterdir()) != [sample] or manifest(sample) != expected:
        raise ValueError(f"Filename, size or SHA-256 mismatch in {folder.name}")


def audit(source, out, expected):
    if manifest(plain(source) / "sample") != expected:
        raise ValueError("Comparison input changed")
    if {p.name for p in plain(out).iterdir()} != {name for _, _, name in schedule()}:
        raise ValueError("Unexpected or missing comparison folders")
    for _, _, name in schedule():
        validate_copy(out / name, expected)
    print(f"{len(APPS)**2 * len(expected)} comparison copies match regenerated SHA-256")


def benchmark(source, out, data, expected, check_volume):
    if not EXE.is_file() or shutil.disk_usage(out).free < 512 * MiB:
        raise ValueError("Build the bench helper and allow 512 MiB free")
    size = sum(len(content) for content in data.values())
    if size * len(APPS)**2 > 120 * MiB:
        raise ValueError("Device comparison would exceed 120 MiB")
    batch = f"compare-{time.time_ns()}"
    local, target = source / batch, out / batch
    local.mkdir()
    src = local / "sample"
    src.mkdir()
    for name, content in data.items():
        with (src / name).open("xb") as f:
            f.write(content)
    if manifest(src) != expected:
        raise ValueError("Invalid comparison inputs")
    for app in ("tera", "tera-verify"):
        portable(local / app, app == "tera-verify")
    check_volume()
    target.mkdir()
    print(batch, flush=True)
    with (local / "results.jsonl").open("x", encoding="utf8", newline="\n") as log:
        for trial, engine, name in schedule():
            check_volume()
            dst = plain(target) / name
            dst.mkdir()
            args = [src, dst, "0", "ask", "--device"]
            subprocess.run([EXE, "--check-empty", *args], check=True)
            if engine.startswith("tera"):
                row = teracopy(local / engine, src, dst, engine == "tera-verify", len(data))
            else:
                start = time.perf_counter()
                with subprocess.Popen([EXE, engine, *args], stdout=subprocess.PIPE) as proc:
                    stdout, _ = proc.communicate(timeout=180)
                    wall = time.perf_counter() - start
                    if proc.returncode:
                        raise RuntimeError(f"{engine} failed with exit code {proc.returncode}")
                    row = json.loads(stdout)
                    row.update(wall=wall, **process_cost(proc))
                    if engine != "shell":
                        row["conflict"] = "ask"
            check_volume()
            start = time.perf_counter()
            validate_copy(dst, expected)
            row.update(check_seconds=time.perf_counter()-start, workload="usb-mixed",
                       trial=trial, engine=engine, files=len(data), bytes=size)
            print(json.dumps(row), file=log, flush=True)
            print(name, round(row["seconds"], 4), "s SHA-256 OK", flush=True)
    audit(local, target, expected)
