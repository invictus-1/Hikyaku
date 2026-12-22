"""Compares Hikyaku with TeraCopy, Explorer and robocopy, on made-up files.

python tools/compare.py <folder for sources> <folder for copies> [rounds] [workload]

"Seconds" is until the program says it is done. "On the drive" adds the time until
Windows has really written everything: only Hikyaku waits for that by itself.

Both folders must be new. Every copy is compared with its source afterwards.
TeraCopy runs from a portable copy of its own, the installed one isn't touched.
Build first: cargo build --release --example trial
"""
import hashlib, json, os, random, shutil, sqlite3, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TRIAL = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")).resolve() / "release/examples/trial.exe"
MB = 1 << 20
WORKLOADS = {
    "small": (3000, 500, 16_000),
    "photos": (300, 2 * MB, 9 * MB),
    "large": (1, 4096 * MB, 4096 * MB),
}
ENGINES = ["hikyaku", "teracopy", "hikyaku unchecked", "teracopy unchecked", "explorer", "robocopy"]


def fixture(folder, name):
    count, low, high = WORKLOADS[name]
    rng = random.Random(7)
    pool = rng.randbytes(64 * MB)
    for i in range(count):
        d = folder / f"group {i // 100:03}"
        d.mkdir(parents=True, exist_ok=True)
        left = rng.randint(low, high)
        with (d / f"file {i:05}.bin").open("wb") as f:
            f.write(i.to_bytes(8, "little"))
            left -= 8
            while left > 0:
                at = rng.randrange(len(pool) // 2)
                left -= f.write(pool[at:at + min(left, 32 * MB)])


def summary(folder):
    files = sorted(p for p in folder.rglob("*") if p.is_file())

    def one(p):
        with p.open("rb") as f:
            return str(p.relative_to(folder)), p.stat().st_size, hashlib.file_digest(f, "sha256").hexdigest()
    with ThreadPoolExecutor(16) as pool:
        return list(pool.map(one, files))


def settle(folder):
    """Waits until every file is on the drive."""
    def one(p):
        with p.open("r+b") as f:
            os.fsync(f.fileno())
    start = time.perf_counter()
    with ThreadPoolExecutor(16) as pool:
        list(pool.map(one, [p for p in folder.rglob("*") if p.is_file()]))
    return time.perf_counter() - start


def portable(path, verify):
    app = Path(os.environ["ProgramFiles"]) / "TeraCopy"
    path.mkdir()
    for name in ["App", "Assets", "Blake3.dll", "Context.dll", "License.txt", "TeraCopy.dll", "TeraCopy.exe",
                 "xxHashAVX2.dll", "xxHashSSE2.dll", "resources.pri", "sorttable.js", "share.html"]:
        (shutil.copytree if (app / name).is_dir() else shutil.copyfile)(app / name, path / name)
    (path / "Portable").touch()
    (path / "Options.ini").write_text(
        f"[Main]\nNoClose=0\n[Transfer]\nHashName={'BLAKE3' if verify else 'xxHash3-64'}\nTestAlways={int(verify)}\n"
        "Threads=2\nBuffers=10\nBufferSize=1048576\n")


def teracopy(folder, src, dst, verify, count):
    logs = lambda: set((folder / "History").glob("*.db")) - {folder / "History/main.db"}
    old = logs()
    subprocess.run([folder / "TeraCopy.exe", "Copy", src, dst, "/SkipAll", "/Close"], cwd=folder,
                   check=True, timeout=300)
    log, = logs() - old
    # Its own times: without starting and closing the program.
    with sqlite3.connect(log.as_uri() + "?mode=ro", uri=True) as db:
        runs = db.execute("select mode,started,finished from Run order by rowid").fetchall()
        if verify:
            same, = db.execute("select count(*) from Source s join Target t on t.file=s.file "
                               "where length(s.hash)=64 and s.hash=t.hash").fetchone()
            assert same == count and [r[0] for r in runs] == [1, 4], "TeraCopy didn't verify"
    return (datetime.fromisoformat(runs[-1][2]) - datetime.fromisoformat(runs[0][1])).total_seconds()


def run(engine, tera, src, dst, count):
    if engine.startswith("teracopy"):
        return teracopy(tera[engine], src, dst, "unchecked" not in engine, count)
    if engine == "robocopy":
        start = time.perf_counter()
        code = subprocess.run(["robocopy", src, dst / src.name, "/E", "/MT:32", "/NFL", "/NDL", "/NJH", "/NJS"],
                              stdout=subprocess.DEVNULL, timeout=300).returncode
        assert code < 8
        return time.perf_counter() - start
    args = {"explorer": ["explorer", src, dst], "hikyaku": ["copy", src, dst],
            "hikyaku unchecked": ["copy", src, dst, "Off"]}[engine]
    out = subprocess.run([TRIAL, *args], stdout=subprocess.PIPE, check=True, timeout=300).stdout
    return json.loads(out)["seconds"]


def main(sources, copies, rounds=3, only=None):
    sources, copies = Path(sources).resolve(), Path(copies).resolve()
    sources.mkdir(parents=True), copies.mkdir(parents=True)
    tera = {"teracopy": copies / "tera", "teracopy unchecked": copies / "tera-unchecked"}
    for name, folder in tera.items():
        portable(folder, "unchecked" not in name)
    for name in [only] if only else WORKLOADS:
        src = sources / name
        fixture(src, name)
        wanted = summary(src)
        size, count = sum(f[1] for f in wanted), len(wanted)
        times = {e: [] for e in ENGINES}
        safe = {e: [] for e in ENGINES}
        for r in range(rounds):
            for engine in ENGINES[r % len(ENGINES):] + ENGINES[:r % len(ENGINES)]:
                dst = copies / f"{name} {r} {engine}"
                dst.mkdir()
                seconds = run(engine, tera, src, dst, count)
                times[engine].append(seconds)
                safe[engine].append(seconds + settle(dst / name))
                assert summary(dst / name) == wanted, f"{engine} made another copy"
                time.sleep(1)
        for engine, t in times.items():
            t.sort()
            middle = t[len(t) // 2]
            print(json.dumps(dict(workload=name, engine=engine, files=count, bytes=size, median=round(middle, 3),
                                  best=round(t[0], 3), worst=round(t[-1], 3), mb_per_s=round(size / 1e6 / middle),
                                  on_the_drive=round(sorted(safe[engine])[len(t) // 2], 3))),
                  flush=True)


if __name__ == "__main__":
    a = sys.argv[1:]
    main(a[0], a[1], int(a[2]) if len(a) > 2 else 3, a[3] if len(a) > 3 else None)
