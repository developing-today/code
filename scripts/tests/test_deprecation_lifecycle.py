import datetime
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import deprecation_lifecycle as dl  # noqa: E402

DEPRECATED = {"stage": "deprecated", "deprecated_since": "2026-01-01",
              "sunset": "2027-01-01", "replacement": "https://x.test/v2"}


class DeprecationLifecycleTest(unittest.TestCase):
    def test_stable_record_valid_and_no_headers(self):
        record = {"stage": "stable"}
        self.assertEqual(dl.validate_record(record), [])
        self.assertEqual(dl.headers(record), {})

    def test_deprecated_requires_sunset_and_replacement(self):
        errors = dl.validate_record({"stage": "deprecated",
                                     "deprecated_since": "2026-01-01"})
        self.assertTrue(any("sunset" in e for e in errors), errors)
        self.assertTrue(any("replacement" in e for e in errors), errors)

    def test_sunset_must_follow_deprecation(self):
        record = {**DEPRECATED, "sunset": "2025-01-01"}
        self.assertTrue(any("after deprecated_since" in e
                            for e in dl.validate_record(record)))

    def test_retired_reserved_for_security_flaws(self):
        record = {**DEPRECATED, "stage": "retired"}
        self.assertTrue(any("security" in e
                            for e in dl.validate_record(record)))
        record["security_flaw"] = True
        self.assertEqual(dl.validate_record(record), [])
        self.assertTrue(dl.validate_transition("stable", "retired"))
        self.assertEqual(dl.validate_transition(
            "stable", "retired", security_flaw=True), [])

    def test_transitions_are_forward_only(self):
        self.assertEqual(dl.validate_transition("stable", "deprecated"), [])
        self.assertTrue(dl.validate_transition("deprecated", "stable"))
        self.assertTrue(dl.validate_transition("stable", "stable"))

    def test_stage_at_sunset_becomes_frozen_shim(self):
        self.assertEqual(
            dl.stage_at(DEPRECATED, datetime.date(2026, 6, 1)), "deprecated")
        self.assertEqual(
            dl.stage_at(DEPRECATED, datetime.date(2027, 1, 1)),
            "frozen-compat-shim")

    def test_headers_and_reflection_checkpoints(self):
        headers = dl.headers(DEPRECATED)
        self.assertTrue(headers["Deprecation"].startswith("@"))
        self.assertTrue(headers["Sunset"].endswith("GMT"))
        self.assertIn('rel="deprecation"', headers["Link"])
        self.assertEqual(
            dl.reflection_due(DEPRECATED, datetime.date(2026, 4, 15)), [90])
        self.assertEqual(
            dl.reflection_due(DEPRECATED, datetime.date(2031, 1, 2)),
            [90, 365, 730, 1825])
        self.assertEqual(
            dl.reflection_due({"stage": "stable"}, datetime.date(2031, 1, 2)),
            [])


if __name__ == "__main__":
    unittest.main()
