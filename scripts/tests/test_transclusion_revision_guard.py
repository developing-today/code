import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import transclusion_revision_guard as guard


class TransclusionGuardTest(unittest.TestCase):
    def plan(self):
        return copy.deepcopy(guard.GOOD_PLAN)

    def test_good_plan_clean(self):
        self.assertEqual(guard.evaluate(self.plan()), [])

    def test_mode_must_be_explicit(self):
        p = self.plan()
        p["mode_explicit_on_edge"] = False
        self.assertTrue(any("explicit" in f for f in guard.evaluate(p)))

    def test_mode_not_inferred(self):
        p = self.plan()
        p["mode_inferred_from_context"] = True
        self.assertTrue(any("inferred" in f for f in guard.evaluate(p)))

    def test_modes_exact(self):
        p = self.plan()
        p["supported_modes"] = ["pinned"]
        self.assertTrue(any("modes" in f for f in guard.evaluate(p)))

    def test_pinned_carries_revision(self):
        p = self.plan()
        p["pinned_carries_immutable_revision"] = False
        self.assertTrue(any("immutable revision" in f for f in guard.evaluate(p)))

    def test_pinned_target_immovable(self):
        p = self.plan()
        p["pinned_target_can_move"] = True
        self.assertTrue(any("must not move" in f for f in guard.evaluate(p)))

    def test_floating_stable_id_and_citation_pinned(self):
        p = self.plan()
        p["floating_keyed_by_stable_entity_id"] = False
        p["citation_requires_pinned"] = False
        self.assertEqual(len(guard.evaluate(p)), 2)

    def test_mode_switch_not_silent(self):
        p = self.plan()
        p["mode_switch_silent"] = True
        self.assertTrue(any("silent" in f for f in guard.evaluate(p)))


if __name__ == "__main__":
    unittest.main()
