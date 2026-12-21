"""Batch reporting tests for boundary, coverage and invalid-input handling."""

from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest

SCRIPT_DIR = str(Path(__file__).resolve().parent)
if SCRIPT_DIR not in sys.path:
    sys.path.insert(0, SCRIPT_DIR)

from roc_wasm_budget import EXCLUSIVE_DEFAULT, WASM_V1
from roc_wasm_budget_report import main


class Report(unittest.TestCase):
    def setUp(self):
        work = TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)

    def fixture(self, name, size):
        artifact = self.root / name
        artifact.write_bytes(WASM_V1 + bytes(size - len(WASM_V1)))
        return artifact

    def invoke(self, *items):
        out, err = StringIO(), StringIO()
        argv = [arg for app, path in items for arg in ("--item", app, str(path))]
        with redirect_stdout(out), redirect_stderr(err):
            try:
                code = main(argv)
            except SystemExit as error:
                code = error.code
        return code, json.loads(out.getvalue()) if out.getvalue() else None, err.getvalue()

    def test_all_within_returns_zero_in_sorted_app_order(self):
        a = self.fixture("first.wasm", EXCLUSIVE_DEFAULT - 1)
        b = self.fixture("second.wasm", 20)
        code, report, err = self.invoke(("zulu/program", b), ("alpha/web", a))
        self.assertEqual((code, err), (0, ""))
        self.assertEqual(report, {"schema": 1, "exclusive_limit_bytes": EXCLUSIVE_DEFAULT,
                                 "items": [
                                     {"app": "alpha/web", "bytes": EXCLUSIVE_DEFAULT - 1, "status": "within"},
                                     {"app": "zulu/program", "bytes": 20, "status": "within"},
                                 ]})

    def test_exact_ceiling_fails_but_preserves_other_measurements(self):
        large = self.fixture("large.wasm", EXCLUSIVE_DEFAULT)
        small = self.fixture("small.wasm", 12)
        code, report, _ = self.invoke(("large/web", large), ("small/web", small))
        self.assertEqual(code, 1)
        self.assertEqual([row["status"] for row in report["items"]], ["over", "within"])

    def test_missing_and_invalid_are_explicit_and_override_budget_failure(self):
        large = self.fixture("large.wasm", EXCLUSIVE_DEFAULT + 1)
        bad = self.root / "bad.wasm"
        bad.write_bytes(b"not a wasm module")
        missing = self.root / "missing.wasm"
        code, report, _ = self.invoke(("bad/web", bad), ("large/web", large), ("missing/web", missing))
        self.assertEqual(code, 2)
        self.assertEqual([row["status"] for row in report["items"]],
                         ["unmeasurable", "over", "unmeasurable"])
        self.assertEqual([row["bytes"] for row in report["items"]],
                         [None, EXCLUSIVE_DEFAULT + 1, None])

    def test_duplicate_slugs_refused_before_any_report(self):
        a = self.fixture("first.wasm", 18)
        code, report, err = self.invoke(("same/web", a), ("same/web", a))
        self.assertEqual((code, report), (2, None))
        self.assertIn("duplicate item", err)

    def test_no_items_or_malformed_labels_make_no_report(self):
        a = self.fixture("first.wasm", 18)
        for items in ((), (("invalid", a),), (("app/web\n", a),), (("app/native", a),), (("app/web", ""),), (("app/web", "  "),)):
            with self.subTest(items=items):
                self.assertEqual(self.invoke(*items)[:2], (2, None))



    def test_summary_and_custom_limit_support_fleet_sweeps(self):
        small = self.fixture("small.wasm", 16)
        big = self.fixture("big.wasm", 32)
        missing = self.root / "missing.wasm"
        out, err = StringIO(), StringIO()
        argv = [
            "--exclusive-limit-bytes", "32",
            "--summary",
            "--item", "alpha/web", str(small),
            "--item", "beta/program", str(big),
            "--item", "gamma/web", str(missing),
        ]
        with redirect_stdout(out), redirect_stderr(err):
            code = main(argv)
        self.assertEqual((code, err.getvalue()), (2, ""))
        report = json.loads(out.getvalue())
        self.assertEqual(report["exclusive_limit_bytes"], 32)
        self.assertEqual(report["summary"], {
            "total": 3,
            "within": 1,
            "over": 1,
            "unmeasurable": 1,
            "total_bytes": 48,
        })

    def test_non_positive_exclusive_limit_rejected(self):
        a = self.fixture("first.wasm", 18)
        for bad_limit in ("0", "-1"):
            out, err = StringIO(), StringIO()
            with redirect_stdout(out), redirect_stderr(err):
                with self.assertRaises(SystemExit) as ctx:
                    main(["--exclusive-limit-bytes", bad_limit, "--item", "app/web", str(a)])
            self.assertEqual(ctx.exception.code, 2)
            self.assertEqual(out.getvalue(), "")
            self.assertIn("positive integer", err.getvalue())


if __name__ == "__main__":
    unittest.main()
