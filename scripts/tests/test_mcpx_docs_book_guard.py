import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import mcpx_docs_book_guard as guard


class BookGuardTest(unittest.TestCase):
    def plan(self):
        return copy.deepcopy(guard.GOOD_PLAN)

    def test_good_plan_clean(self):
        self.assertEqual(guard.evaluate(self.plan()), [])

    def test_missing_level_named(self):
        p = self.plan()
        p["levels"] = ["overview", "manual"]
        self.assertTrue(any("levels" in f for f in guard.evaluate(p)))

    def test_levels_as_sections_refused(self):
        p = self.plan()
        p["levels_are_sections"] = True
        self.assertTrue(any("sections" in f for f in guard.evaluate(p)))

    def test_missing_agent_twin_named(self):
        p = self.plan()
        p["agent_twin_every_page"] = False
        self.assertTrue(any("twin" in f for f in guard.evaluate(p)))

    def test_reference_must_be_generated(self):
        p = self.plan()
        p["reference_generated_from_code"] = False
        self.assertTrue(any("generated" in f for f in guard.evaluate(p)))

    def test_hand_edited_reference_refused(self):
        p = self.plan()
        p["hand_edited_reference"] = True
        self.assertTrue(any("drift" in f for f in guard.evaluate(p)))

    def test_level1_path_enforced(self):
        p = self.plan()
        p["level1_path"] = ["home", "compendium"]
        self.assertTrue(any("level 1" in f for f in guard.evaluate(p)))

    def test_ci_ownership_and_platform_link(self):
        p = self.plan()
        p["ci_checks_owned_by_testing_trackers"] = False
        p["platform_tracker_linked"] = False
        findings = guard.evaluate(p)
        self.assertEqual(len(findings), 2)


if __name__ == "__main__":
    unittest.main()
