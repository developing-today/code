import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from requirement_crosswalk_guard import Crosswalk, CrosswalkError


class RequirementCrosswalkGuardTest(unittest.TestCase):
    def setUp(self):
        self.x = Crosswalk("b" * 40)

    def test_pin_required(self):
        with self.assertRaises(CrosswalkError):
            Crosswalk("main")
        with self.assertRaises(CrosswalkError):
            Crosswalk(None)

    def test_duplicate_refused(self):
        self.x.add("R1", "research", source="charter")
        with self.assertRaises(CrosswalkError):
            self.x.add("R1", "research", source="charter")

    def test_unknown_classification_refused(self):
        with self.assertRaises(CrosswalkError):
            self.x.add("R1", "done-ish", source="charter")

    def test_verified_requires_evidence(self):
        with self.assertRaises(CrosswalkError):
            self.x.add("R1", "verified_existing", source="charter")
        self.x.add(
            "R1", "verified_existing", source="charter", evidence="pkgs/fleet test"
        )

    def test_superseded_requires_rationale(self):
        with self.assertRaises(CrosswalkError):
            self.x.add("R1", "superseded", source="handoff")

    def test_blocked_requires_blocker(self):
        with self.assertRaises(CrosswalkError):
            self.x.add("R1", "blocked", source="charter")
        self.x.add("R1", "blocked", source="charter", blocker="#123")

    def test_unverified_never_covered(self):
        self.x.add("R1", "unverified", source="charter")
        self.x.add("R2", "verified_existing", source="charter", evidence="PR #2")
        self.assertEqual(self.x.coverage(), 0.5)
        self.assertEqual(self.x.census()["unverified"], 1)

    def test_ownership_difference_flagged(self):
        self.x.add(
            "R1",
            "open_implementation",
            source="charter",
            owner="pm-stack",
            charter_owner="fleet",
        )
        self.x.add(
            "R2", "research", source="charter", owner="fleet", charter_owner="fleet"
        )
        self.assertEqual(self.x.ownership_flags(), ["R1"])


if __name__ == "__main__":
    unittest.main()
