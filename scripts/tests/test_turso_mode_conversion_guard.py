#!/usr/bin/env python3
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from turso_mode_conversion_guard import evaluate


def good():
    return {
        "mode_evidence": "db_list_type_column",
        "plan": "export_import",
        "steps": ["export", "copy_to_target_basename", "import", "verify_type"],
        "desired_type": "Turso",
        "target_type": "Turso",
        "claimed_converted": True,
    }


class TursoModeConversionGuardTest(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(evaluate(good()), [])

    def test_empty_record_flagged(self):
        self.assertTrue(evaluate({}))

    def test_rename_plan_flagged(self):
        rec = good()
        rec["plan"] = "rename"
        self.assertTrue(any("rename" in f for f in evaluate(rec)))

    def test_fork_plan_flagged(self):
        rec = good()
        rec["plan"] = "fork"
        self.assertTrue(any("inherits" in f for f in evaluate(rec)))

    def test_missing_step_flagged(self):
        rec = good()
        rec["steps"] = ["export", "import", "verify_type"]
        self.assertTrue(any("copy_to_target_basename" in f for f in evaluate(rec)))

    def test_verify_not_final_flagged(self):
        rec = good()
        rec["steps"] = ["export", "verify_type", "copy_to_target_basename", "import"]
        self.assertTrue(any("not the final" in f for f in evaluate(rec)))

    def test_source_dropped_early_flagged(self):
        rec = good()
        rec["source_dropped_before_verify"] = True
        self.assertTrue(any("dropped before" in f for f in evaluate(rec)))

    def test_wrong_target_type_flagged(self):
        rec = good()
        rec["target_type"] = "SQLite"
        self.assertTrue(any("!=" in f for f in evaluate(rec)))


if __name__ == "__main__":
    unittest.main()
