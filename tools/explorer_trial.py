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


STEPS = ("ready", "cancel", "skip", "cut", "keep", "replace", "desktop")


def cases(tag):
    return {f"{tag}-{key}.txt": f"Incoming {tag} {key}\r\n".encode("ascii")
            for key in STEPS[1:]}


def old_versions(tag):
    return {f"{tag}-{key}.txt": f"Previous {tag} {key}\r\n".encode("ascii")
            for key in ("cancel", "skip", "keep", "replace")}


def prepare_final():
    # No shell commands, desktop writes, clipboard access or app launch.
    BASE.mkdir(exist_ok=True)
    plain(BASE)
    tag = f"Hikyaku-final-{time.time_ns()}"
    root = BASE / tag
    root.mkdir()
    for label, entries in ((INPUT, cases(tag)), (OUTPUT, old_versions(tag)),
                           ("Incoming reference", cases(tag)), ("Previous reference", old_versions(tag))):
        folder = root / label
        folder.mkdir()
        for key, data in entries.items():
            with (folder / key).open("xb") as f:
                f.write(data)
    print(tag, "created. All four folders are inside local. No transfer started.")


def exact_file(path, data):
    info = plain(path)
    if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1 or info.st_size != len(data):
        raise ValueError(f"Unexpected file type, link count or size for {path.name}")
    if hashlib.sha256(path.read_bytes()).digest() != hashlib.sha256(data).digest():
        raise ValueError(f"SHA-256 mismatch for {path.name}")


def audit_final(tag, through, desktop):
    if not re.fullmatch(r"Hikyaku-final-[0-9]{12,}", tag):
        raise ValueError("Supply only the generated final trial name")
    if (through == "desktop") != (desktop is not None):
        raise ValueError("Supply the isolated desktop path only for the final step")
    plain(BASE)
    root = BASE / tag
    plain(root)
    incoming, previous = cases(tag), old_versions(tag)
    expected = {INPUT: incoming.copy(), OUTPUT: previous.copy(),
                "Incoming reference": incoming, "Previous reference": previous}
    if {p.name for p in root.iterdir()} != set(expected):
        raise ValueError("Unexpected trial layout")
    observed = {}
    for label in expected:
        plain(root / label)
        observed[label] = {p.name for p in (root / label).iterdir()}

    def retained(folder, original, kind):
        pattern = re.escape(original) + r"\.hikyaku-[0-9a-f]+-[0-9]+-" + kind
        matches = [key for key in observed[folder] if re.fullmatch(pattern, key)]
        if len(matches) != 1:
            raise ValueError(f"Expected exactly one {kind} file for {original}")
        return matches[0]

    for step in STEPS[1:STEPS.index(through)+1]:
        if step not in ("cut", "keep", "replace"):
            continue
        original = f"{tag}-{step}.txt"
        saved = retained(INPUT, original, "moved")
        expected[INPUT][saved] = expected[INPUT].pop(original)
        if step == "replace":
            old = retained(OUTPUT, original, "previous")
            expected[OUTPUT][old] = previous[original]
        dst = original.replace(".txt", " (2).txt") if step == "keep" else original
        expected[OUTPUT][dst] = incoming[original]

    for label, files in expected.items():
        if observed[label] != set(files):
            raise ValueError(f"Missing or duplicate entries in {label}: {sorted(observed[label] ^ set(files))}")
        for name, data in files.items():
            exact_file(root / label / name, data)
    count = sum(map(len, expected.values()))
    if desktop is not None:
        if not desktop.is_absolute() or ".." in desktop.parts:
            raise ValueError("Choose the isolated test account's absolute desktop directory")
        for folder in (*reversed(desktop.parents), desktop):
            plain(folder)
        name = f"{tag}-desktop.txt"
        # Restrict the audit to our tagged files. Never hash unrelated desktop data.
        if {p.name for p in desktop.glob(tag + "*")} != {name}:
            raise ValueError("Expected exactly one tagged desktop copy")
        exact_file(desktop / name, incoming[name])
        count += 1
    print(through, count, "files matched by name, length and regenerated SHA-256")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--prepare", action="store_true")
    mode.add_argument("--audit", metavar="TRIAL")
    mode.add_argument("--prepare-final", action="store_true")
    mode.add_argument("--audit-final", metavar="TRIAL")
    parser.add_argument("--through", choices=STEPS)
    parser.add_argument("--desktop", type=Path)
    parser.add_argument("--repeat", action="store_true", help="Expect a second approved copy of 01-copy.txt")
    args = parser.parse_args()
    if args.repeat and not args.audit:
        parser.error("--repeat applies only to the original copy audit")
    if (args.through or args.desktop) and not args.audit_final:
        parser.error("Choose --audit-final with these options")
    if args.prepare_final:
        prepare_final()
    elif args.audit_final:
        if not args.through:
            parser.error("Choose the last completed step with --through")
        audit_final(args.audit_final, args.through, args.desktop)
    elif args.prepare:
        prepare()
    else:
        audit(args.audit, args.repeat)
