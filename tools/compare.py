"""Run from the repository root on Windows. Never reuses an output folder."""
import argparse
import ctypes
from datetime import datetime
import hashlib
import json
import os
from pathlib import Path
import random
import shutil
import sqlite3
import stat
import subprocess
import time

MiB = 1024**2
BASE = Path("local").resolve()
EXE = (Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "release/examples/bench.exe").resolve()
APPS = ["shell", "tera", "Off", "tera-verify", "BLAKE3"]
WORKERS = ["1", "2", "4", "8", "16", "32"]
SMALL_WORKERS = ["2", "4", "8", "16", "32"]
PAIR = ["baseline", "candidate"]


def process_cost(proc):
    """Use the completed process handle so short-lived peaks aren't sampled away."""
    class Counters(ctypes.Structure):
        _fields_ = [("size", ctypes.c_uint32), ("faults", ctypes.c_uint32),
                    ("peak_working_set", ctypes.c_size_t), ("other", ctypes.c_size_t * 7)]

    win = ctypes.WinDLL("kernel32", use_last_error=True)
    handle = ctypes.c_void_p(int(proc._handle))
    times = [ctypes.c_uint64() for _ in range(4)]
    if not win.GetProcessTimes(handle, *(ctypes.byref(t) for t in times)):
        raise ctypes.WinError(ctypes.get_last_error())
    mem = Counters()
    mem.size = ctypes.sizeof(mem)
    if not win.K32GetProcessMemoryInfo(handle, ctypes.byref(mem), mem.size):
        raise ctypes.WinError(ctypes.get_last_error())
    return {"cpu_seconds": (times[2].value + times[3].value) / 10_000_000,
            "peak_working_set": mem.peak_working_set}


def payloads(name):
    """The same deterministic bytes feed fixture creation and read-only audits."""
    rng = random.Random(73)
    sizes = {"large": [1024*MiB],
             "pipeline": [64*MiB+137],
             "small": [8192] * 1200,
             "mixed": [512, 8192, 65536, 512*1024, MiB, 4*MiB]*40}[name]
    def chunks(n):
        while n:
            size = min(MiB, n)
            yield rng.randbytes(size)
            n -= size
    for i, n in enumerate(sizes):
        folder = Path() if name in ("large", "pipeline") else Path(f"group-{i%16:02}")
        yield folder / f"part-{i:04}.bin", n, chunks(n)


def fixture(path, name):
    path.mkdir(parents=True)
    size = count = 0
    for relative, n, chunks in payloads(name):
        file = path / relative
        file.parent.mkdir(exist_ok=True)
        with file.open("xb") as out:
            out.writelines(chunks)
        count += 1
        size += n
    return size, count


def reference(name):
    expected = {}
    for relative, n, chunks in payloads(name):
        digest = hashlib.sha256()
        for block in chunks:
            digest.update(block)
        if relative.parent != Path():
            expected[str(relative.parent)] = None
        expected[str(relative)] = (n, digest.hexdigest())
    return expected


def plain(path):
    info = path.lstat()
    if getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT:
        raise ValueError(f"Unexpected reparse point: {path}")
    return path


def manifest(root):
    data = {}
    # Explicit enumeration propagates access failures even inside an expected
    # empty directory. Check reparse points before descending.
    pending = [plain(root)]
    while pending:
        for p in pending.pop().iterdir():
            info = plain(p).lstat()
            key = str(p.relative_to(root))
            if stat.S_ISDIR(info.st_mode):
                data[key] = None
                pending.append(p)
            elif stat.S_ISREG(info.st_mode) and info.st_nlink == 1:
                with p.open("rb") as f:
                    data[key] = (info.st_size, hashlib.file_digest(f, "sha256").hexdigest())
            else:
                raise ValueError(f"Unexpected link or unsupported fixture entry: {key}")
    return data


def audit_only(folder, rounds, automatic=False, mixed_workers=False, paired=False, small_workers=False,
               pair_workload=None):
    """No launches or writes. Derive the required runs independently of the logs."""
    root = plain(folder).resolve(strict=True)
    if root.parent != BASE or not root.name.startswith(("bench-", "automatic-")):
        raise ValueError("Choose a benchmark directory immediately below local/")
    workloads = ("mixed",) if mixed_workers or paired else ("small", "mixed", "large")
    engines = WORKERS if mixed_workers else ["BLAKE3"] if automatic else APPS
    if paired:
        engines = PAIR
    if small_workers:
        workloads, engines = ("small",), SMALL_WORKERS
    if pair_workload:
        workloads, engines = (pair_workload,), PAIR
    required = {f"run-{i}-{name}-{key}" for i in range(rounds)
                for name in workloads for key in engines}
    actual = {p.name for p in root.glob("run-*")}
    if required != actual:
        raise ValueError(f"Unexpected or missing runs: {sorted(required ^ actual)[:5]}")
    sources = plain(root / "source")
    if {p.name for p in sources.iterdir()} != set(workloads):
        raise ValueError("Unexpected source workload set")
    count = 0
    for name in workloads:
        expected = reference(name)
        if manifest(sources / name) != expected:
            raise ValueError(f"Source differs from generated bytes: {name}")
        for i in range(rounds):
            for key in engines:
                run = plain(root / f"run-{i}-{name}-{key}")
                if list(run.iterdir()) != [run / name] or manifest(run / name) != expected:
                    raise ValueError(f"Output differs from generated bytes: {run.name}")
                count += sum(v is not None for v in expected.values())
        print(name, "source and outputs match generated SHA-256", flush=True)
    print(len(required), "runs,", count, "output files verified")


def portable(path, verify):
    app = Path(os.environ["ProgramFiles"]) / "TeraCopy"
    path.mkdir()
    for name in ["App", "Assets", "Blake3.dll", "Context.dll", "License.txt", "TeraCopy.dll",
                 "TeraCopy.exe", "xxHashAVX2.dll", "xxHashSSE2.dll", "resources.pri",
                 "sorttable.js", "share.html"]:
        src = app / name
        if src.is_dir():
            shutil.copytree(src, path / name)
        else:
            shutil.copyfile(src, path / name)
    (path / "Portable").touch(exist_ok=False)
    algo = "BLAKE3" if verify else "xxHash3-64"
    with (path / "Options.ini").open("x") as f:
        f.write(f"[Main]\nNoClose=0\n[Transfer]\nHashName={algo}\nTestAlways={int(verify)}\n"
                "Threads=2\nBuffers=10\nBufferSize=1048576\n")


def teracopy(folder, src, dst, verify, count, timeout=180):
    def logs():
        return set((folder / "History").glob("*.db")) - {folder / "History/main.db"}
    old = logs()
    start = time.perf_counter()
    proc = subprocess.Popen([folder / "TeraCopy.exe", "Copy", src, dst, "/SkipAll", "/Close"],
                            cwd=folder, creationflags=subprocess.CREATE_NO_WINDOW)
    if proc.wait(timeout=timeout):
        raise RuntimeError("TeraCopy failed")
    wall = time.perf_counter() - start
    log, = logs() - old
    with sqlite3.connect(log.as_uri()+"?mode=ro", uri=True) as conn:
        runs = conn.execute("select mode,started,finished,options from Run order by rowid").fetchall()
        if [r[0] for r in runs] != ([1, 4] if verify else [1]):
            raise ValueError(f"Unexpected phases {runs}")
        if verify:
            matched, = conn.execute("select count(*) from Source s join Target t on t.file=s.file "
                                    "where length(s.hash)=64 and s.hash=t.hash").fetchone()
            if matched != count or json.loads(runs[0][3])["hash"].upper() != "BLAKE3":
                raise ValueError("TeraCopy did not record matching BLAKE3 hashes")
        start = datetime.fromisoformat(runs[0][1])
        end = datetime.fromisoformat(runs[-1][2])
        return dict(seconds=(end-start).total_seconds(), wall=wall, **process_cost(proc),
                    algorithm=json.loads(runs[0][3])["hash"])


def benchmark(root, rounds, tune, automatic=False, review=False, mixed_workers=False, baseline=None,
              small_workers=False, pair_workload=None):
    if not EXE.is_file():
        raise ValueError("Build the release bench example first")
    root.mkdir(parents=True)
    if baseline and (not baseline.is_file() or baseline.samefile(EXE)):
        raise ValueError("Choose a separate baseline benchmark helper")
    if pair_workload and not baseline:
        raise ValueError("Specify a trusted earlier helper for paired trials")
    if mixed_workers or baseline or small_workers:
        tune = review = True
    if not tune and not automatic:
        portable(root / "tera", False)
        portable(root / "tera-verify", True)
    workloads = ["mixed"] if mixed_workers or baseline else ["small", "mixed", "large"]
    if small_workers or pair_workload:
        workloads = [pair_workload or "small"]
    for name in workloads:
        src = root / "source" / name
        size, count = fixture(src, name)
        expected = reference(name)
        if manifest(src) != expected:
            raise ValueError("Generated source failed independent verification")
        apps = WORKERS if tune and name != "large" else APPS
        if tune and name == "large":
            apps = ["1", "0"]
        if automatic:
            apps = ["BLAKE3"]
        if baseline:
            apps = PAIR
        if small_workers:
            apps = SMALL_WORKERS
        for trial in range(rounds):
            order = apps[trial % len(apps):] + apps[:trial % len(apps)]
            for key in order:
                if (small_workers or pair_workload) and manifest(src) != expected:
                    raise ValueError("Source changed before timed copy")
                dst = root / f"run-{trial}-{name}-{key}"
                dst.mkdir()
                if key.startswith("tera"):
                    result = teracopy(root / key, src, dst, key == "tera-verify", count)
                else:
                    start = time.perf_counter()
                    policy = "ask" if automatic or review else "skip"
                    helper = baseline if key == "baseline" else EXE
                    workers = "4" if baseline else key if tune else "0"
                    if name == "pipeline":
                        workers = "0"  # One auto file worker with parallel block reads.
                    with subprocess.Popen([helper, "BLAKE3" if tune else key, src, dst,
                                           workers, policy],
                                          stdout=subprocess.PIPE) as proc:
                        stdout, _ = proc.communicate()
                        elapsed = time.perf_counter() - start
                        if proc.returncode:
                            raise RuntimeError(f"{key} failed with exit code {proc.returncode}")
                        result = json.loads(stdout)
                        if (small_workers or pair_workload) and result["workers"] != (int(workers) or 1):
                            raise ValueError("Requested and actual worker counts differ")
                        result.update(wall=elapsed, **process_cost(proc))
                        if key != "shell":
                            result["conflict"] = policy
                check = time.perf_counter()
                if list(dst.iterdir()) != [dst / name] or manifest(dst / name) != expected:
                    raise ValueError(f"Output differs: {dst}")
                result.update(check_seconds=time.perf_counter()-check, workload=name,
                              trial=trial+1, engine=key, files=count, bytes=size)
                print(name, trial+1, key, round(result["seconds"], 4),
                      round(size/MiB/result["seconds"], 2), "MiB/s SHA-256 OK", flush=True)
                with (root / "results.jsonl").open("a") as f:
                    print(json.dumps(result), file=f, flush=True)
        if manifest(src) != expected:
            raise ValueError("Source changed during benchmark")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--tune", action="store_true")
    parser.add_argument("--mixed-workers", action="store_true", help="Sweep 1 to 32 workers on verified mixed files with conflict review")
    parser.add_argument("--small-workers", action="store_true", help="Sweep 2 to 32 workers on verified 8 KiB files with conflict review")
    parser.add_argument("--pair-workload", choices=("small", "mixed", "pipeline"),
                        help="Choose a verified paired workload. The default with --baseline is mixed.")
    parser.add_argument("--baseline", type=Path, help="Alternate a trusted earlier bench.exe with the current build")
    parser.add_argument("--automatic", action="store_true", help="Just Hikyaku with collision review enabled and BLAKE3 verification")
    parser.add_argument("--review", action="store_true", help="Use Hikyaku's collision review during the full comparison")
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--audit-only", type=Path, help="Recheck existing benchmark data without copying or launching any transfer program")
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("Choose a positive number of rounds")
    if args.pair_workload and not args.audit_only and not args.baseline:
        parser.error("--pair-workload needs --baseline for new trials")
    if sum((args.automatic, args.tune, args.review, args.mixed_workers, args.small_workers,
            bool(args.baseline or args.pair_workload))) > 1:
        parser.error("Choose one benchmark mode")
    if args.audit_only:
        if args.tune:
            parser.error("Read-only audit supports comparison and automatic runs")
        audit_only(args.audit_only, args.rounds, args.automatic, args.mixed_workers, bool(args.baseline),
                   args.small_workers, args.pair_workload)
        raise SystemExit(0)
    destination = BASE / f"bench-{time.time_ns()}"
    print(destination.name, flush=True)
    benchmark(destination, args.rounds, args.tune, args.automatic, args.review, args.mixed_workers,
              args.baseline.resolve() if args.baseline else None, args.small_workers, args.pair_workload)
