"""Read-only Windows audit of retained NVMe benchmark suites.

Use from the repository root. No transfers, cleanup, reboots or startup entries.
"""
import argparse
import ctypes
from pathlib import Path
import re
import time

from compare import BASE, audit_only, plain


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
    return all(t + 60_000_000_000 < boot_ns for t in log_times)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--same-session", action="store_true",
                        help="Allow an ordinary reread without evidence of a restart")
    parser.add_argument("--optimizations", action="store_true",
                        help="Check only the small-file and pipeline comparison suites")
    args = parser.parse_args()
    suites = OPTIMIZATIONS if args.optimizations else SUITES
    found = retained(suites)
    uptime = ctypes.WinDLL("kernel32").GetTickCount64
    uptime.restype = ctypes.c_uint64
    times = [(folder / "results.jsonl").stat().st_mtime_ns for folder in found.values()]
    if not args.same_session and not logs_precede_boot(times, time.time_ns(), uptime()):
        parser.error("At least one result log is too recent for this boot. Wait for a normal restart.")
    for name, rounds, options in suites:
        print("Checking", name, flush=True)
        audit_only(found[name], rounds, **options)
    print(len(suites), "suites passed.", "Ordinary reread only." if args.same_session
          else "The published trial logs predate the estimated Windows boot time.")


if __name__ == "__main__":
    main()
