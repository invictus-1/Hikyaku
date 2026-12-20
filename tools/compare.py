"""Run from the repository root on Windows. Never reuses an output folder."""
import argparse
from datetime import datetime
import hashlib
import json
import os
from pathlib import Path
import random
import shutil
import sqlite3
import subprocess
import time

MiB = 1024**2
BASE = Path("local").resolve()
EXE = Path("target/release/examples/bench.exe").resolve()
APPS = ["shell", "tera", "Off", "tera-verify", "BLAKE3"]


def fixture(path, name):
    path.mkdir(parents=True)
    rng = random.Random(73)
    sizes = {"large": [1024*MiB],
             "small": [8192] * 1200,
             "mixed": [512, 8192, 65536, 512*1024, MiB, 4*MiB]*40}[name]
    for i, n in enumerate(sizes):
        directory = path if name == "large" else path / f"group-{i%16:02}"
        directory.mkdir(exist_ok=True)
        with (directory / f"part-{i:04}.bin").open("xb") as out:
            while n:
                size = min(MiB, n)
                out.write(rng.randbytes(size))
                n -= size
    return sum(sizes), len(sizes)


def manifest(root):
    data = {}
    for p in root.rglob("*"):
        key = str(p.relative_to(root))
        if p.is_dir():
            data[key] = None
        else:
            with p.open("rb") as f:
                data[key] = (p.stat().st_size, hashlib.file_digest(f, "sha256").hexdigest())
    return data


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


def teracopy(folder, src, dst, verify, count):
    def logs():
        return set((folder / "History").glob("*.db")) - {folder / "History/main.db"}
    old = logs()
    start = time.perf_counter()
    proc = subprocess.Popen([folder / "TeraCopy.exe", "Copy", src, dst, "/SkipAll", "/Close"],
                            cwd=folder, creationflags=subprocess.CREATE_NO_WINDOW)
    if proc.wait(timeout=180):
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
        return dict(seconds=(end-start).total_seconds(), wall=wall,
                    algorithm=json.loads(runs[0][3])["hash"])


def benchmark(root, rounds, tune, automatic=False):
    if not EXE.is_file():
        raise ValueError("Build the release bench example first")
    root.mkdir(parents=True)
    if not tune and not automatic:
        portable(root / "tera", False)
        portable(root / "tera-verify", True)
    for name in ["small", "mixed", "large"]:
        src = root / "source" / name
        size, count = fixture(src, name)
        expected = manifest(src)
        apps = ["1", "2", "4", "8", "16", "32"] if tune and name != "large" else APPS
        if tune and name == "large":
            apps = ["1", "0"]
        if automatic:
            apps = ["BLAKE3"]
        for trial in range(rounds):
            order = apps[trial % len(apps):] + apps[:trial % len(apps)]
            for key in order:
                dst = root / f"run-{trial}-{name}-{key}"
                dst.mkdir()
                if key.startswith("tera"):
                    result = teracopy(root / key, src, dst, key == "tera-verify", count)
                else:
                    start = time.perf_counter()
                    r = subprocess.run([EXE, "BLAKE3" if tune else key, src, dst,
                                        key if tune else "0", "ask" if automatic else "skip"],
                                       check=True, capture_output=True)
                    result = json.loads(r.stdout)
                    result["wall"] = time.perf_counter() - start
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
    parser.add_argument("--automatic", action="store_true", help="Just Hikyaku with collision review enabled and BLAKE3 verification")
    parser.add_argument("--rounds", type=int, default=5)
    args = parser.parse_args()
    destination = BASE / f"bench-{time.time_ns()}"
    print(destination.name, flush=True)
    if args.automatic and args.tune:
        parser.error("Choose one benchmark mode")
    benchmark(destination, args.rounds, args.tune, args.automatic)
