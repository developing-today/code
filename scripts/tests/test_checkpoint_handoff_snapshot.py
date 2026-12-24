import json
import os
import sys
import unittest
from dataclasses import asdict

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from checkpoint_handoff_snapshot import Checkpoint, SnapshotError


def snap(**over):
    base = dict(
        objective="land the slice",
        done=["claim"],
        remaining=["merge"],
        paths=["scripts/x.py"],
        branch="lane-im",
        commit="abc123",
        test_state="passed",
        blocker_edges=[],
        hydration_refs=["issue:9465"],
        cursor="comments:1",
        next_action="open the PR",
        author="felix",
        created_at="2026-12-24T18:45:00Z",
    )
    base.update(over)
    return Checkpoint(**base)


class CheckpointHandoffSnapshotTest(unittest.TestCase):
    def test_round_trip_interoperability(self):
        s = snap()
        self.assertEqual(Checkpoint.from_json(s.to_json()), s)

    def test_handoff_never_implies_completion(self):
        with self.assertRaises(SnapshotError):
            snap(next_action="", blocker_edges=[]).validate()

    def test_blocked_handoff_without_next_action_ok(self):
        snap(next_action="", blocker_edges=["blocked_by:123"]).validate()

    def test_done_remaining_overlap_refused(self):
        with self.assertRaises(SnapshotError):
            snap(done=["merge"], remaining=["merge"]).validate()

    def test_unknown_fields_refused_not_dropped(self):
        data = json.loads(snap().to_json())
        data["surprise"] = True
        with self.assertRaises(SnapshotError):
            Checkpoint.from_json(json.dumps(data))

    def test_missing_fields_refused(self):
        data = json.loads(snap().to_json())
        del data["cursor"]
        with self.assertRaises(SnapshotError):
            Checkpoint.from_json(json.dumps(data))

    def test_bad_test_state_and_schema_refused(self):
        with self.assertRaises(SnapshotError):
            snap(test_state="green-ish").validate()
        with self.assertRaises(SnapshotError):
            snap(schema=2).validate()

    def test_resume_brief_names_anchor_and_next(self):
        brief = snap().resume_brief()
        self.assertIn("lane-im@abc123", brief)
        self.assertIn("Next: open the PR", brief)


if __name__ == "__main__":
    unittest.main()
