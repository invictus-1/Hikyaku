"""Exercise the retained-data checks without creating files or launching transfer apps."""
from pathlib import Path
import sys
import unittest
import json
import stat
from types import SimpleNamespace
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))

import compare
import device_compare
import device_trial
import report
import restart_audit
import storage_matrix


class BenchmarkTests(unittest.TestCase):
    def test_verified_comparisons_match_rotation_and_payload(self):
        for name, rounds, options in restart_audit.OPTIMIZATIONS:
            log = ROOT / "docs" / (name + ".jsonl")
            rows = [json.loads(line) for line in log.read_text(encoding="utf8").splitlines()]
            sweep = options.get("small_workers")
            engines = compare.SMALL_WORKERS if sweep else compare.PAIR
            workload = options.get("pair_workload", "small")
            files, size = (1, 64*compare.MiB+137) if workload == "pipeline" else report.WORK["small"]
            self.assertEqual(len(rows), rounds * len(engines))
            for position, row in enumerate(rows):
                trial, step = divmod(position, len(engines))
                engine = engines[(trial+step) % len(engines)]
                workers = int(engine) if sweep else 1 if workload == "pipeline" else 4
                self.assertEqual((row["trial"], row["engine"], row["workers"]), (trial+1, engine, workers))
                self.assertEqual((row["files"], row["bytes"], row["workload"]), (files, size, workload))
                self.assertEqual((row["storage"], row["conflict"]), (5, "ask"))
                for metric in ("flush_workers", "verify_workers"):
                    self.assertGreater(row["phase_seconds"][metric], 0)

    def test_cross_report_matches_checked_in_results(self):
        source = ROOT / "docs" / "cross-volume.jsonl"
        chart = ROOT / "docs" / "cross-volume.html"
        expected = chart.read_text(encoding="utf8")
        self.assertEqual(report.chart_html(source, cross=True), expected)
        for field, wrong in (("cache", "post-restart"), ("source_media", "network"), ("helper", "0"*64)):
            rows = source.read_text(encoding="utf8").splitlines()
            rows[0] = json.dumps({**json.loads(rows[0]), field: wrong})
            altered = "\n".join(rows)
            with patch.object(Path, "read_text", return_value=altered), self.assertRaises(ValueError):
                report.chart_html(source, cross=True)

    def test_large_cross_report_requires_one_complete_rotation(self):
        source = ROOT / "docs" / "cross-large.jsonl"
        chart = ROOT / "docs" / "cross-large.html"
        self.assertEqual(report.chart_html(source, cross_large=True), chart.read_text(encoding="utf8"))
        rows = source.read_text(encoding="utf8").splitlines()
        self.assertEqual(len(rows), 25)
        first = json.loads(rows[0])
        for invalid in (rows[1:], rows + rows[:1], [rows[1], rows[0]] + rows[2:],
                        [json.dumps(dict(first, helper="0"*64))] + rows[1:],
                        [json.dumps(dict(first, workload="small"))] + rows[1:],
                        [json.dumps(dict(first, cache="post-restart"))] + rows[1:]):
            with patch.object(Path, "read_text", return_value="\n".join(invalid)), self.assertRaises(ValueError):
                report.chart_html(source, cross_large=True)

    def test_storage_matrix_cache_and_budget(self):
        warm = storage_matrix.schedule("warm", None)
        self.assertEqual(len(set(warm)), 25)
        for i in range(5):
            self.assertEqual({e for _, e in warm[i::5]}, set(compare.APPS))
        for app in compare.APPS:
            self.assertEqual(storage_matrix.schedule("post-restart", app), [(1, app)])
        for wrong in [("post-restart", None), ("warm", "shell"), ("unknown", None)]:
            with self.assertRaises(ValueError):
                storage_matrix.schedule(*wrong)
        with self.assertRaises(ValueError):
            storage_matrix.space(ROOT, report.WORK["large"][1], len(warm), 300)

    def test_restart_needs_all_logs_before_boot_with_margin(self):
        t = 10**18
        old = t - 62_000_000_000
        self.assertFalse(restart_audit.logs_precede_boot([], t, 1000))
        self.assertTrue(restart_audit.logs_precede_boot([old], t, 1000))
        self.assertFalse(restart_audit.logs_precede_boot([old, t], t, 1000))
        self.assertFalse(restart_audit.logs_precede_boot([old + 10**9], t, 1000))

    def test_inaccessible_directory_is_not_empty(self):
        with patch.object(Path, "iterdir", side_effect=PermissionError):
            with self.assertRaises(PermissionError):
                compare.manifest(ROOT)

    def test_a_link_cannot_count_as_an_independent_copy(self):
        linked = SimpleNamespace(st_mode=stat.S_IFREG, st_nlink=2)
        with patch.object(Path, "iterdir", return_value=[ROOT / "fixture"]), \
                patch.object(Path, "lstat", return_value=linked), \
                patch.object(Path, "open") as opened:
            with self.assertRaisesRegex(ValueError, "link"):
                compare.manifest(ROOT)
            opened.assert_not_called()

    def test_saved_matrix_plan_cannot_redirect_the_drive_audit(self):
        root = Path(ROOT.anchor)
        target = root / "Hikyaku-validation-1234567890123"
        for path in (root, target):
            self.assertEqual(restart_audit.matrix_parent(root, str(path)), path)
        for path in ("", "relative", root / "unrelated", root / "Hikyaku-validation-1",
                     target / "nested", target / ".." / target.name):
            with self.assertRaises(ValueError):
                restart_audit.matrix_parent(root, str(path))

    def test_device_order_and_budget(self):
        schedule = list(device_compare.schedule())
        self.assertEqual(len({name for _, _, name in schedule}), 25)
        sample = list(device_trial.payload().values())[:12]
        size = sum(map(len, sample))
        self.assertEqual((len(sample), size), report.USB["usb-mixed"])
        self.assertLessEqual(size * len(schedule), 120 * compare.MiB)
        for i in range(5):
            self.assertEqual({e for _, e, _ in schedule[i::5]}, set(compare.APPS))
            self.assertEqual({e for r, e, _ in schedule if r == i + 1}, set(compare.APPS))

    def test_report_rejects_incomplete_and_duplicate_trials(self):
        log = ROOT / "docs" / "usb.jsonl"
        report.dataset(log, report.USB)
        rows = log.read_text(encoding="utf8").splitlines()
        for bad in (rows[:-1], rows + rows[:1]):
            with patch.object(Path, "read_text", return_value="\n".join(bad)):
                with self.assertRaises(ValueError):
                    report.dataset(log, report.USB)


if __name__ == "__main__":
    unittest.main()
