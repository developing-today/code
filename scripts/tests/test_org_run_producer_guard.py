import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from org_run_producer_guard import GOOD, findings


class OrgRunProducerGuardTest(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(findings(GOOD), [])

    def test_unset_producer_flagged(self):
        self.assertTrue(
            any("unattributable" in f for f in findings({**GOOD, "producer": None}))
        )

    def test_empty_command_refused(self):
        self.assertTrue(any("empty" in f for f in findings({**GOOD, "command": ""})))

    def test_whitespace_command_refused(self):
        self.assertTrue(
            any("empty" in f for f in findings({**GOOD, "command": " \n\t"}))
        )

    def test_reserved_producer_flagged(self):
        self.assertTrue(
            any("reserved" in f for f in findings({**GOOD, "producer": "unknown"}))
        )

    def test_non_slug_producer_flagged(self):
        self.assertTrue(
            any("slug" in f for f in findings({**GOOD, "producer": "Lane LG!"}))
        )

    def test_missing_target_flagged(self):
        out = findings({**GOOD, "repo": "", "ref": None})
        self.assertEqual(len([f for f in out if "ambiguous" in f]), 2)

    def test_run_name_must_carry_producer(self):
        out = findings({**GOOD, "run_name": "org-run fix-fix6-fleet-cli-1"})
        self.assertTrue(any("run_name" in f for f in out))


if __name__ == "__main__":
    unittest.main()
