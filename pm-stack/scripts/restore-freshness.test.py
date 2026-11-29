#!/usr/bin/env python3
"""Oracle: doc/pm-stack/restore-drills/2026-11.md (2026-11-23 laptop-off
drill, run 3) and the #1258 RPO target table in
doc/pm-stack/COLD-RESTORE-RUNBOOK.md.

The drill restored every store from one dashboard generation finished
2026-11-22T10:41:20Z and declared loss at 2026-11-23T07:10:27Z; its
per-store verdicts were: aggregator MISS (15 min target), Kaneo MISS
(1 h), Grist met (24 h), Pad met (24 h). Replaying that generation at
that declare time through this reporter must reproduce those four
verdicts from the generation's age (20h29m) alone. (The drill's RPO
figures are measured to each store's newest restored record; this
reporter measures the generation age an operator can know before a
restore — the verdicts agree on the drill's own timestamps.)

No live services; every record is a fixture. Run:
python3 -I pm-stack/scripts/restore-freshness.test.py
"""

from datetime import datetime, timedelta, timezone
import io
import json
from pathlib import Path
import random
import runpy
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout

MODULE = runpy.run_path(str(Path(__file__).with_name("restore-freshness.py")))
evaluate = MODULE["evaluate"]
evaluate_file = MODULE["evaluate_file"]
main = MODULE["main"]
RPO_TARGETS = MODULE["RPO_TARGETS"]

DRILL_FINISHED = "2026-11-22T10:41:20Z"
DRILL_DECLARED = datetime(2026, 11, 23, 7, 10, 27, tzinfo=timezone.utc)
DRILL_SHA256 = "8f4cec6c499162e6051828dcf7b224d0c6a92d49b5a7081462f1d0ae4102106a"


def verified_record(finished_at, **overrides):
    record = {
        "date": "2026-11-22",
        "startedAt": None,
        "finishedAt": finished_at,
        "result": "complete",
        "failingStep": None,
        "archiveSha256": DRILL_SHA256,
        "destinations": {name: "ok" for name in ("local", "r2", "drive")},
    }
    record.update(overrides)
    return record


class DrillReplayTest(unittest.TestCase):
    def test_drill_verdicts_reproduced(self):
        # Oracle: the 2026-11-23 drill's per-store verdict table.
        finished_iso, age, verdicts = evaluate(
            verified_record(DRILL_FINISHED), DRILL_DECLARED
        )
        self.assertEqual(finished_iso, DRILL_FINISHED)
        self.assertEqual(age, timedelta(hours=20, minutes=29, seconds=7))
        by_store = {store: within for store, _t, within, _g in verdicts}
        self.assertEqual(
            by_store,
            {"aggregator": False, "kaneo": False, "grist": True, "pad": True},
        )

    def test_targets_are_the_1258_table(self):
        # Oracle: runbook target table / #3989 criterion 5.
        self.assertEqual(
            dict(RPO_TARGETS),
            {
                "aggregator": timedelta(minutes=15),
                "kaneo": timedelta(hours=1),
                "grist": timedelta(hours=24),
                "pad": timedelta(hours=24),
            },
        )


class FreshnessBoundaryTest(unittest.TestCase):
    def test_within_iff_age_not_past_target(self):
        # Property: for every store, within ⟺ age <= target, swept
        # deterministically across and around each boundary.
        now = datetime(2026, 11, 29, 12, 0, 0, tzinfo=timezone.utc)
        rng = random.Random(3989)
        ages = [timedelta(seconds=s) for s in (-1, 0, 1, 899, 900, 901,
                                              3599, 3600, 3601,
                                              86399, 86400, 86401)]
        ages += [timedelta(seconds=rng.randrange(0, 200000))
                 for _ in range(200)]
        for age in ages:
            if age < timedelta(0):
                continue  # future finish times are refused separately
            finished = (now - age).isoformat().replace("+00:00", "Z")
            _iso, got_age, verdicts = evaluate(verified_record(finished), now)
            self.assertEqual(got_age, age)
            for _store, target, within, gap in verdicts:
                self.assertEqual(within, age <= target)
                self.assertEqual(gap, age - target)


class UnverifiedGenerationTest(unittest.TestCase):
    """Fail closed: an unverified generation yields no verdicts."""

    NOW = datetime(2026, 11, 29, 12, 0, 0, tzinfo=timezone.utc)
    FRESH = "2026-11-29T11:59:00Z"

    def assert_unverified(self, record):
        with self.assertRaises(ValueError):
            evaluate(record, self.NOW)

    def test_failed_generation(self):
        self.assert_unverified(
            verified_record(self.FRESH, result="failed", failingStep="copy-r2")
        )

    def test_missing_archive_identity(self):
        self.assert_unverified(verified_record(self.FRESH, archiveSha256=None))

    def test_unverified_copy_leg(self):
        record = verified_record(self.FRESH)
        record["destinations"] = {"local": "ok", "r2": "ok", "drive": "failed"}
        self.assert_unverified(record)

    def test_missing_finish_time(self):
        record = verified_record(self.FRESH)
        del record["finishedAt"]
        self.assert_unverified(record)

    def test_future_finish_time(self):
        self.assert_unverified(verified_record("2026-11-29T12:00:01Z"))

    def test_naive_finish_time(self):
        self.assert_unverified(verified_record("2026-11-29T11:59:00"))

    def test_not_an_object(self):
        self.assert_unverified(["complete"])


class MainTest(unittest.TestCase):
    def run_main(self, argv):
        out, err = io.StringIO(), io.StringIO()
        with redirect_stdout(out), redirect_stderr(err):
            code = main(argv)
        return code, out.getvalue(), err.getvalue()

    def write_record(self, directory, record):
        path = Path(directory) / "record.json"
        path.write_text(json.dumps(record))
        return str(path)

    def test_drill_replay_through_main(self):
        with tempfile.TemporaryDirectory() as directory:
            path = self.write_record(directory, verified_record(DRILL_FINISHED))
            code, out, _err = self.run_main(
                ["--record", path, "--now", "2026-11-23T07:10:27Z"]
            )
        self.assertEqual(code, 1)
        self.assertIn("RESTORE POINT: generation 2026-11-22", out)
        self.assertIn("aggregator RPO: age 20h29m vs target 15m00s — EXCEEDS", out)
        self.assertIn("kaneo RPO: age 20h29m vs target 1h00m — EXCEEDS", out)
        self.assertIn("grist RPO: age 20h29m vs target 24h00m — WITHIN", out)
        self.assertIn("pad RPO: age 20h29m vs target 24h00m — WITHIN", out)
        self.assertIn("VERDICT: NOT FRESH — 2 of 4 stores past RPO target", out)

    def test_fresh_generation_exits_zero(self):
        with tempfile.TemporaryDirectory() as directory:
            path = self.write_record(
                directory, verified_record("2026-11-29T11:55:00Z")
            )
            code, out, _err = self.run_main(
                ["--record", path, "--now", "2026-11-29T12:00:00Z"]
            )
        self.assertEqual(code, 0)
        self.assertIn("VERDICT: FRESH — all 4 stores within RPO targets", out)

    def test_unverified_prints_no_verdicts(self):
        with tempfile.TemporaryDirectory() as directory:
            path = self.write_record(
                directory,
                verified_record("2026-11-29T11:55:00Z", result="failed"),
            )
            code, out, err = self.run_main(
                ["--record", path, "--now", "2026-11-29T12:00:00Z"]
            )
        self.assertEqual(code, 1)
        self.assertNotIn("RPO:", out)
        self.assertIn("no verified restore point", err)

    def test_unreadable_and_malformed_records(self):
        with tempfile.TemporaryDirectory() as directory:
            missing = str(Path(directory) / "absent.json")
            code, _out, err = self.run_main(["--record", missing])
            self.assertEqual(code, 1)
            self.assertIn("no verified restore point", err)
            bad = Path(directory) / "bad.json"
            bad.write_text("{not json")
            code, _out, err = self.run_main(["--record", str(bad)])
            self.assertEqual(code, 1)
            self.assertIn("no verified restore point", err)

    def test_evaluate_file_matches(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "record.json"
            path.write_text(json.dumps(verified_record(DRILL_FINISHED)))
            _iso, age, _v = evaluate_file(path, DRILL_DECLARED)
        self.assertEqual(age, timedelta(hours=20, minutes=29, seconds=7))


class UsageContractTest(unittest.TestCase):
    """#3352: strict parsing — anything unaccounted for exits 2."""

    def assert_usage_error(self, argv):
        with redirect_stderr(io.StringIO()):
            with self.assertRaises(SystemExit) as caught:
                main(argv)
        self.assertEqual(caught.exception.code, 2)

    def test_unknown_flag(self):
        self.assert_usage_error(["--record", "x.json", "--bogus"])

    def test_positional(self):
        self.assert_usage_error(["--record", "x.json", "extra"])

    def test_abbreviation_refused(self):
        self.assert_usage_error(["--rec", "x.json"])

    def test_missing_record(self):
        self.assert_usage_error([])

    def test_naive_now(self):
        self.assert_usage_error(
            ["--record", "x.json", "--now", "2026-11-29T12:00:00"]
        )

    def test_malformed_now(self):
        self.assert_usage_error(["--record", "x.json", "--now", "tomorrow"])


if __name__ == "__main__":
    unittest.main()
