"""Read-only Windows audit of retained NVMe benchmark suites.

Use from the repository root. No transfers, cleanup, reboots or startup entries.
"""
import argparse
import ctypes
import json
from pathlib import Path
import re
import time

from compare import BASE, audit_only, plain
import storage_matrix


# Published log, number of rotations and read-only audit options.
SUITES = (
    ("review", 5, {}),
    ("automatic", 5, {"automatic": True}),
    ("mixed-workers", 6, {"mixed_workers": True}),
    ("mixed-pairs", 10, {"paired": True}),
    ("phases", 3, {"automatic": True}),
)
OPTIMIZATIONS = (
    ("small-workers", 5, {"small_workers": True}),
    ("small-pairs", 8, {"pair_workload": "small"}),
    ("pipeline-pairs", 8, {"pair_workload": "pipeline"}),
)


def retained(suites=SUITES):
    docs = Path(__file__).resolve().parents[1] / "docs"
    logs = {name: (docs / (name + ".jsonl")).read_bytes().splitlines()
            for name, *_ in suites}
    found = {}
    for folder in plain(BASE).iterdir():
        if not re.fullmatch(r"(bench|automatic)-[0-9]{12,}", folder.name):
            continue
        log = plain(folder) / "results.jsonl"
        if not log.exists() or plain(log).stat().st_size > 1024 * 1024:
            continue
        rows = log.read_bytes().splitlines()
        for name, expected in logs.items():
            if rows != expected:
                continue
            if name in found:
                raise ValueError(f"Ambiguous local logs for {name}")
            found[name] = folder
    if missing := logs.keys() - found.keys():
        raise ValueError(f"No matching retained dataset for {sorted(missing)}")
    return found


def logs_precede_boot(log_times, current_ns, uptime_ms):
    # Leave a minute of margin for clock resolution and minor adjustments.
    # An uptime estimate cannot prove a physical power cycle.
    boot_ns = current_ns - uptime_ms * 1_000_000
    return bool(log_times) and all(t + 60_000_000_000 < boot_ns for t in log_times)


def matrix_parent(root, saved):
    # Never follow a journal or trial plan to a different share or folder.
    path = Path(saved)
    if path == root or (path.parent == root and re.fullmatch(r"Hikyaku-validation-[0-9]{12,}", path.name)):
        return path
    raise ValueError("Choose the original second drive. Unexpected test parent.")


def matrix_plans(root):
    if not root.is_absolute() or root != Path(root.anchor) or not re.fullmatch("[A-Za-z]:", root.drive):
        raise ValueError("Supply the original local drive root")
    storage_matrix.directory(root)
    docs = Path(__file__).resolve().parents[1] / "docs"
    published = {}
    for name in ("cross-volume", "cross-large"):
        for line in (docs / (name + ".jsonl")).read_bytes().splitlines():
            published.setdefault(json.loads(line)["workload"], []).append(line)
    rotation = storage_matrix.schedule("warm", None)
    if set(published) != set(storage_matrix.CASES):
        raise ValueError("Missing or unexpected workload in published logs")
    for lines in published.values():
        rows = list(map(json.loads, lines))
        if [(r["trial"], r["engine"]) for r in rows] != rotation:
            raise ValueError("Incomplete or reordered benchmark")
    plans = {}
    for folder in storage_matrix.directory(BASE).iterdir():
        if not re.fullmatch(r"Hikyaku-matrix-[0-9]{12,}", folder.name):
            continue
        log = plain(folder) / "results.jsonl"
        if not log.exists() or plain(log).stat().st_size > 1024 * 1024:
            continue
        lines = log.read_bytes().splitlines()
        for case, expected in published.items():
            if lines != expected:
                continue
            if case in plans:
                raise ValueError(f"Ambiguous trials for {case}")
            plan = plain(folder / "trial.json")
            if plan.stat().st_size > 16384:
                raise ValueError("Oversized trial plan")
            info = json.loads(plan.read_bytes())
            parent = matrix_parent(root, info["parent"])
            row = json.loads(lines[0])
            if (info["case"], info["cache"], info["engine"], info["helper"], info["size"]) != (
                    case, "warm", None, row["helper"], row["bytes"]):
                raise ValueError("Saved plan differs from published benchmark")
            storage_matrix.pair(parent, folder, parent / folder.name, info)
            plans[case] = (parent, folder.name, log.stat().st_mtime_ns)
    if set(plans) != set(published):
        raise ValueError("Missing retained trial. Keep all original inputs, copies and logs.")
    return plans


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--same-session", action="store_true",
                        help="Allow an ordinary reread without evidence of a restart")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--optimizations", action="store_true",
                      help="Check only the small-file and pipeline comparison suites")
    mode.add_argument("--cross-drive", type=Path, metavar="ROOT",
                      help="Recheck all three published warm workloads on the original second drive")
    args = parser.parse_args()
    suites = OPTIMIZATIONS if args.optimizations else SUITES
    plans = matrix_plans(args.cross_drive) if args.cross_drive else None
    found = {} if plans else retained(suites)
    uptime = ctypes.WinDLL("kernel32").GetTickCount64
    uptime.restype = ctypes.c_uint64
    times = [(folder / "results.jsonl").stat().st_mtime_ns for folder in found.values()]
    if plans:
        times.extend(t for _, _, t in plans.values())
    if not args.same_session and not logs_precede_boot(times, time.time_ns(), uptime()):
        parser.error("At least one result log is too recent for this boot. Wait for a normal restart.")
    if plans:
        for case in storage_matrix.CASES:
            parent, tag, _ = plans[case]
            print("Checking", case, flush=True)
            storage_matrix.trial(parent, tag, budget=0, audit=True)
        print("3 cross-drive suites passed.", "Ordinary reread only." if args.same_session
              else "The published trial logs predate the estimated Windows boot time.")
        return
    for name, rounds, options in suites:
        print("Checking", name, flush=True)
        audit_only(found[name], rounds, **options)
    print(len(suites), "suites passed.", "Ordinary reread only." if args.same_session
          else "The published trial logs predate the estimated Windows boot time.")


if __name__ == "__main__":
    main()
