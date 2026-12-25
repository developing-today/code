#!/usr/bin/env python3
"""Tests for babysitter-escalation.py (#5065).

Oracle: the #2021 babysitter design section 4 payload shape, as
implemented in the conductor instruction's escalation-records section
(#5065 / task 16803) - every field present, the seven-value verdict
vocabulary, ladder steps 1..4, and stall_minutes as the whole-minute
difference between first_seen_at and last_activity_at. Run:
  python3 -m unittest scripts.test_babysitter_escalation
(or execute this file directly).
"""

import importlib.util
import json
import pathlib
import unittest

HERE = pathlib.Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location(
    "babysitter_escalation", HERE / "babysitter-escalation.py"
)
mod = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(mod)


def good_record(**overrides):
    record = {
        "schema": "babysitter-escalation:v1",
        "session_id": "ses_example",
        "location": "laptop-openchamber",
        "bound": {"task_id": 123, "issue": "developing-today/code#5065", "pr": None},
        "verdict": "stalled",
        "first_seen_at": "2026-11-03T10:00:00Z",
        "last_activity_at": "2026-11-03T10:47:00Z",
        "stall_minutes": 47,
        "pool": {
            "provider": "workhorse",
            "model": "m1",
            "used_percent": 42,
            "state": "open",
        },
        "nudges_used_today": 1,
        "ladder_step_reached": 2,
        "action_taken": "second nudge failed; rerouted pool",
        "blocker_verbatim": None,
        "recommended_next": "reroute pool or park hand-back",
        "evidence": ["https://example.invalid/session"],
    }
    record.update(overrides)
    return record


def report_text(record):
    return "Cycle report prose.\n\n```json\n" + json.dumps(record, indent=2) + "\n```\n"


class ValidateTests(unittest.TestCase):
    def test_design_worked_example_is_valid(self):
        # The design section 4 worked example: silent 47 min, one
        # nudge used, pool open, ladder step 2.
        self.assertEqual(mod.validate_record(good_record()), [])

    def test_every_field_required(self):
        for field in mod.TOP_FIELDS:
            record = good_record()
            del record[field]
            self.assertIn(f"missing field: {field}", mod.validate_record(record))

    def test_bound_and_pool_fields_required(self):
        record = good_record(bound={"task_id": 1})
        errors = mod.validate_record(record)
        self.assertIn("missing field: bound.issue", errors)
        self.assertIn("missing field: bound.pr", errors)
        record = good_record(pool={"provider": "p"})
        errors = mod.validate_record(record)
        self.assertIn("missing field: pool.model", errors)

    def test_verdict_vocabulary(self):
        self.assertTrue(mod.validate_record(good_record(verdict="confused")))
        for verdict in mod.VERDICTS:
            self.assertEqual(mod.validate_record(good_record(verdict=verdict)), [])

    def test_ladder_step_bounds(self):
        for bad in (0, 5, "2"):
            self.assertTrue(mod.validate_record(good_record(ladder_step_reached=bad)))

    def test_stall_minutes_must_match_timestamps(self):
        errors = mod.validate_record(good_record(stall_minutes=46))
        self.assertTrue(any("stall_minutes 46" in e for e in errors))

    def test_waiting_record_with_verbatim_blocker(self):
        record = good_record(
            verdict="waiting",
            blocker_verbatim="Which bucket should this use?",
        )
        self.assertEqual(mod.validate_record(record), [])


class TallyTests(unittest.TestCase):
    def test_no_escalation_cycle_counts_zero_and_is_valid(self):
        _, report = mod.tally(["Conductor: nothing to sweep or dispatch.\n"])
        self.assertEqual(report["records"], 0)
        self.assertEqual(report["invalid"], 0)

    def test_counts_by_verdict_and_step_across_channels(self):
        texts = [
            report_text(good_record()),
            # The same shape delivered as a bare object in an issue note.
            json.dumps(
                good_record(
                    verdict="waiting", ladder_step_reached=4, blocker_verbatim="q?"
                )
            ),
        ]
        _, report = mod.tally(texts)
        self.assertEqual(report["records"], 2)
        self.assertEqual(report["valid"], 2)
        self.assertEqual(report["by_verdict"], {"stalled": 1, "waiting": 1})
        self.assertEqual(report["by_ladder_step"], {"2": 1, "4": 1})

    def test_unparseable_schema_claim_is_invalid_not_dropped(self):
        _, report = mod.tally(
            ['```json\n{"schema": "babysitter-escalation:v1", broken\n```']
        )
        self.assertEqual(report["records"], 1)
        self.assertEqual(report["invalid"], 1)

    def test_unrelated_json_is_ignored(self):
        _, report = mod.tally(['{"schema": "other:v9", "x": 1}'])
        self.assertEqual(report["records"], 0)


class ArgContractTests(unittest.TestCase):
    def test_usage_errors(self):
        for argv in ([], ["--format"], ["--format", "yaml", "f"], ["--bogus", "f"]):
            with self.assertRaises(ValueError):
                mod.parse_args(argv)

    def test_stdin_dash_is_a_file(self):
        self.assertEqual(mod.parse_args(["-"]), ("text", ["-"]))


if __name__ == "__main__":
    unittest.main()
