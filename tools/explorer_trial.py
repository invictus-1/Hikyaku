"""Prepare a new isolated Explorer trial or audit a previous one without launching apps."""
import argparse
import hashlib
from pathlib import Path
import re
import stat
import time

BASE = Path(__file__).resolve().parents[1] / "local"
INPUT = "Hikyaku input"
OUTPUT = "Hikyaku output"
SAMPLES = {name + ".txt": f"Hikyaku Ctrl+V test {name}\r\n".encode("ascii")
           for name in ("01-copy", "02-cut", "03-conflict", "04-cancel", "05-stale")}
ORIGINALS = {k: b"Existing version\r\n" for k in SAMPLES if k[:2] in ("03", "04", "05")}


def plain(path):
    info = path.lstat()
    if path.is_symlink() or getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT:
        raise ValueError(f"Unexpected redirect at {path.name}")
    return info


def prepare():
    BASE.mkdir(exist_ok=True)
    plain(BASE)
    root = BASE / f"Explorer-{time.time_ns()}"
    root.mkdir()
    for name, files in ((INPUT, SAMPLES), ("Reference", SAMPLES), (OUTPUT, ORIGINALS)):
        folder = root / name
        folder.mkdir()
        for filename, data in files.items():
            with (folder / filename).open("xb") as f:
                f.write(data)
    print(root.name, "created. No transfer started.")


def audit(name, repeat=False):
    if not re.fullmatch(r"Explorer-[0-9]+", name):
        raise ValueError("Use the trial name only, e.g. Explorer-1234")
    plain(BASE)
    root = BASE / name
    plain(root)
    outputs = {**ORIGINALS, "01-copy.txt": SAMPLES["01-copy.txt"],
               "03-conflict (2).txt": SAMPLES["03-conflict.txt"]}
    if repeat:
        outputs["01-copy (2).txt"] = SAMPLES["01-copy.txt"]
    expected = {INPUT: SAMPLES, "Reference": SAMPLES, OUTPUT: outputs}
    if {p.name for p in root.iterdir()} != set(expected):
        raise ValueError("Unexpected or missing trial folders")
    count = 0
    for label, files in expected.items():
        folder = root / label
        plain(folder)
        if {p.name for p in folder.iterdir()} != set(files):
            raise ValueError(f"Unexpected or missing entries in {label}")
        for filename, data in files.items():
            path = folder / filename
            info = plain(path)
            if (not stat.S_ISREG(info.st_mode) or info.st_size != len(data)
                    or hashlib.sha256(path.read_bytes()).digest() != hashlib.sha256(data).digest()):
                raise ValueError(f"Mismatch in {label}/{filename}")
            count += 1
    print(f"{count} files verified by name, length and independently regenerated SHA-256")
    return count


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--prepare", action="store_true")
    mode.add_argument("--audit", metavar="TRIAL")
    parser.add_argument("--repeat", action="store_true", help="Expect a second approved copy of 01-copy.txt")
    args = parser.parse_args()
    if args.prepare:
        if args.repeat:
            parser.error("--repeat applies only to an audit")
        prepare()
    else:
        audit(args.audit, args.repeat)
