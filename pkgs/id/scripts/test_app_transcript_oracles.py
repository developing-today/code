"""Check the hand-authored ID research oracles, not a guest implementation."""
import json
import unittest
from pathlib import Path

EVIDENCE = Path(__file__).resolve().parents[1] / "book/research/evidence"
COUNTS = {
    "colony/two-deliveries": 8,
    "orbit-arcade/edge-descent": 5,
    "burrow/detour-to-exit": 5,
    "cells/translated-glider": 5,
    "sketch/redo-as-new-stroke": 6,
    "mind-map/same-label-distinct-nodes": 4,
}
UNCHANGED = {
    ("colony/two-deliveries", 2): "pack-full",
    ("orbit-arcade/edge-descent", 2): "already-folded",
    ("orbit-arcade/edge-descent", 4): "presentation-only",
    ("burrow/detour-to-exit", 3): "blocked-rock",
    ("cells/translated-glider", 3): "recovered",
    ("sketch/redo-as-new-stroke", 1): "preview-only",
    ("sketch/redo-as-new-stroke", 2): "preview-only",
    ("sketch/redo-as-new-stroke", 6): "already-folded",
    ("mind-map/same-label-distinct-nodes", 4): "refused-cycle",
}


class TranscriptOracleTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.vectors = json.loads((EVIDENCE / "app-vectors.json").read_text(encoding="utf-8"))
        cls.prior = json.loads((EVIDENCE / "app-fixtures.json").read_text(encoding="utf-8"))

    def test_six_scenarios_and_thirty_three_ordered_steps(self):
        vectors = self.vectors
        self.assertEqual(vectors["format"], "id-program-proposed-play-transcripts")
        self.assertEqual(vectors["version"], 1)
        counts = {}
        for case in vectors["scenarios"]:
            self.assertNotIn(case["id"], counts)
            steps = case["steps"]
            counts[case["id"]] = len(steps)
            self.assertEqual([step["n"] for step in steps], list(range(1, len(steps) + 1)))
        self.assertEqual(counts, COUNTS)
        self.assertEqual(sum(counts.values()), 33)

    def test_prior_cases_and_complete_projections(self):
        earlier_ids = [fixture["id"] for fixture in self.prior["fixtures"]]
        self.assertEqual(len(earlier_ids), len(set(earlier_ids)))
        for case in self.vectors["scenarios"]:
            with self.subTest(case=case["id"]):
                self.assertIn(case["prior_fixture"], earlier_ids)
                self.assertEqual(case["id"].split("/")[0], case["prior_fixture"])
                shape = {key: type(value) for key, value in case["initial"].items()}
                self.assertTrue(shape)
                for step in case["steps"]:
                    self.assertEqual({key: type(value) for key, value in step["after"].items()}, shape)
                    self.assertIsInstance(step["outcome"], str)
                    self.assertTrue(step["outcome"].strip())
                    self.assertTrue(step["input"]["kind"].strip())

    def test_refusals_replay_presentation_and_restore_leave_records_unchanged(self):
        checked = set()
        for case in self.vectors["scenarios"]:
            previous = case["initial"]
            for step in case["steps"]:
                key = case["id"], step["n"]
                if key in UNCHANGED:
                    with self.subTest(case=key[0], step=key[1]):
                        self.assertEqual(step["outcome"], UNCHANGED[key])
                        self.assertEqual(step["after"], previous)
                    checked.add(key)
                previous = step["after"]
        self.assertEqual(checked, UNCHANGED.keys())

    def test_replay_and_reopen_point_to_earlier_commits(self):
        for case in self.vectors["scenarios"]:
            seen = set()
            for step in case["steps"]:
                with self.subTest(case=case["id"], step=step["n"]):
                    action = step["input"]
                    kind = action["kind"]
                    if kind == "Redeliver":
                        self.assertIn(action["ref"], seen)
                    elif kind == "CheckpointAndReopen":
                        self.assertIn(action["at"], seen)
                    name = "id" if kind == "QueueControls" else "event"
                    if name in action:
                        event = action[name]
                        self.assertNotIn(event, seen)
                        seen.add(event)


if __name__ == "__main__":
    unittest.main()
