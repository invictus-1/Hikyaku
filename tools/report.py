"""Render a five-round --review comparison into a self-contained offline report."""
import argparse
import json
import math
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ENGINES = ("Off", "shell", "tera", "BLAKE3", "tera-verify")
WORK = {"small": (1200, 9830400), "mixed": (240, 233656320), "large": (1, 1073741824)}
USB = {"usb-mixed": (12, 4927488)}
CROSS = {key: WORK[key] for key in ("small", "mixed")}
CROSS_LARGE = {"large": WORK["large"]}
FIELDS = ("seconds", "wall", "cpu_seconds", "peak_working_set", "check_seconds")


def dataset(path, workloads=WORK):
    return validate([json.loads(line) for line in path.read_text(encoding="utf-8").splitlines()], workloads)


def validate(rows, workloads):
    groups = {w: {e: [None] * 5 for e in ENGINES} for w in workloads}
    for r in rows:
        work, engine, trial = r["workload"], r["engine"], r["trial"]
        slots = groups[work][engine]
        if type(trial) != int or not 1 <= trial <= 5 or slots[trial-1] is not None:
            raise ValueError("Duplicate or invalid trial")
        if (r["files"], r["bytes"]) != workloads[work]:
            raise ValueError("Inconsistent workload")
        if engine in ("Off", "BLAKE3") and r["conflict"] != "ask":
            raise ValueError("Expected Hikyaku conflict review")
        if engine == "tera-verify" and r["algorithm"].upper() != "BLAKE3":
            raise ValueError("Expected BLAKE3")
        values = [r[k] for k in FIELDS]
        if not all(type(v) in (float, int) and math.isfinite(v) and v > 0 for v in values):
            raise ValueError("Invalid timing or memory data")
        slots[trial-1] = values
    if any(None in trials for suite in groups.values() for trials in suite.values()):
        raise ValueError("Comparison is incomplete")
    return groups


def chart_html(source, usb=False, cross=False, cross_large=False):
    if sum((usb, cross, cross_large)) > 1:
        raise ValueError("Choose one comparison")
    rows = [json.loads(line) for line in source.read_text(encoding="utf8").splitlines()]
    workloads = CROSS_LARGE if cross_large else CROSS if cross else USB if usb else WORK
    if any(row["workload"] not in workloads for row in rows):
        raise ValueError("Unexpected workload in comparison")
    groups = validate(rows, workloads)
    if cross or cross_large:
        if len({r["helper"] for r in rows}) != 1 or not re.fullmatch("[0-9a-f]{64}", rows[0]["helper"]) or any(
            (r["cache"], r["source_media"], r["destination_media"]) != ("warm", "NVMe", "NVMe")
            for r in rows
        ):
            raise ValueError("Expected one helper and warm NVMe runs")
        order = ["shell", "tera", "Off", "tera-verify", "BLAKE3"]
        expected = [(i+1, engine) for i in range(5) for engine in order[i:] + order[:i]]
        for work in workloads:
            actual = [(r["trial"], r["engine"]) for r in rows if r["workload"] == work]
            if actual != expected:
                raise ValueError("Cross-drive rotation changed")
    template = Path(__file__).with_name("report.html").read_text(encoding="utf-8")
    scene = (ROOT / "assets/scene.svg").read_text(encoding="utf-8")
    result = template.replace("@SCENE@", scene).replace("@DATA@", json.dumps(groups, separators=(",", ":")))
    if cross or cross_large:
        result = result.replace("@TITLE@", "Cross-drive large file" if cross_large else "Cross-drive comparison")
        result = result.replace("@TOTAL@", "25 runs　·　25 files　·　25 GiB" if cross_large
                                else "50 runs　·　36,000 files　·　5.67 GiB")
        result = result.replace("@DRIVES@", "NVMe to NVMe　·　Warm cache")
        result = result.replace("@CACHE@", " Copy-only completion may include buffered writes.")
    result = result.replace("@TITLE@", "USB transfer benchmark" if usb else "Windows transfer benchmark")
    result = result.replace("@TOTAL@", "25 runs　·　300 files　·　117.48 MiB" if usb else "75 runs　·　36,025 files　·　30.67 GiB")
    result = result.replace("@DRIVES@", "NVMe to USB flash drive" if usb else "Single NVMe drive")
    result = result.replace("@CACHE@", " Copy-only results can include buffered writes. These short runs measure completion times, not sustained hardware speeds." if usb else "")
    return result


def render(source, output, usb=False, cross=False, cross_large=False):
    result = chart_html(source, usb, cross, cross_large)
    with output.open("x", encoding="utf-8", newline="\n") as f:
        f.write(result)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--usb", action="store_true", help="Render a small 25-run device comparison")
    mode.add_argument("--cross", action="store_true", help="Render the 50-run NVMe comparison")
    mode.add_argument("--cross-large", action="store_true", help="Render the 25-run 1 GiB NVMe comparison")
    args = parser.parse_args()
    render(args.source, args.output, args.usb, args.cross, args.cross_large)
