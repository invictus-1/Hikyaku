"""Render a five-round --review comparison into a self-contained offline report."""
import argparse
import json
import math
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ENGINES = ("Off", "shell", "tera", "BLAKE3", "tera-verify")
WORK = {"small": (1200, 9830400), "mixed": (240, 233656320), "large": (1, 1073741824)}
FIELDS = ("seconds", "wall", "cpu_seconds", "peak_working_set", "check_seconds")


def dataset(path):
    groups = {w: {e: [None] * 5 for e in ENGINES} for w in WORK}
    for line in path.read_text(encoding="utf-8").splitlines():
        r = json.loads(line)
        work, engine, trial = r["workload"], r["engine"], r["trial"]
        slots = groups[work][engine]
        if type(trial) != int or not 1 <= trial <= 5 or slots[trial-1] is not None:
            raise ValueError("Duplicate or invalid trial")
        if (r["files"], r["bytes"]) != WORK[work]:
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


def render(source, output):
    groups = dataset(source)
    template = Path(__file__).with_name("report.html").read_text(encoding="utf-8")
    scene = (ROOT / "assets/scene.svg").read_text(encoding="utf-8")
    result = template.replace("@SCENE@", scene).replace("@DATA@", json.dumps(groups, separators=(",", ":")))
    with output.open("x", encoding="utf-8", newline="\n") as f:
        f.write(result)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    render(args.source, args.output)
