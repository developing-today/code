import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from wearable_snapshot import (
    GENERIC_LABEL, MAX_STALE_SECONDS, MAX_UPDATES_PER_HOUR,
    PinnedItem, Snapshot, UpdateBudget, make_snapshot,
)

ITEM = PinnedItem("id://checklist/42", "private title", done=False)


class WearableSnapshotTest(unittest.TestCase):
    def test_snapshot_carries_no_private_content(self):
        snap = make_snapshot(ITEM, now=1000)
        self.assertNotIn(b"private", snap.payload())
        self.assertIn(b"id://checklist/42", snap.payload())

    def test_locked_face_is_generic_only(self):
        snap = make_snapshot(ITEM, now=1000)
        face = snap.face(locked=True, now=1000, compact=False)
        self.assertEqual(face["label"], GENERIC_LABEL)
        self.assertIsNone(face["state"])

    def test_unlocked_face_shows_state_not_title(self):
        snap = make_snapshot(ITEM, now=1000)
        face = snap.face(locked=False, now=1000)
        self.assertEqual(face["state"], "open")
        self.assertNotIn("private", str(face))

    def test_stale_tile_never_mutates_and_defers_to_phone(self):
        snap = make_snapshot(ITEM, now=1000)
        later = 1000 + MAX_STALE_SECONDS + 1
        self.assertTrue(snap.face(locked=False, now=later)["stale"])
        self.assertEqual(snap.tap(now=later), "open-on-phone")
        with self.assertRaises(PermissionError):
            snap.mutate("toggle")

    def test_revoked_or_removed_tile_opens_auth_check_only(self):
        for kwargs in ({"reader_revoked": True}, {"removed": True}):
            snap = Snapshot(ITEM.item_id, False, 1000, **kwargs)
            self.assertEqual(snap.tap(now=1000), "authorization-check")
            self.assertIsNone(snap.face(locked=False, now=1000)["state"])

    def test_fresh_tap_opens_exact_item(self):
        snap = make_snapshot(ITEM, now=1000)
        self.assertEqual(snap.tap(now=1000), "open-item")

    def test_update_budget_bounds_count_and_bytes(self):
        snap = make_snapshot(ITEM, now=1000)
        budget = UpdateBudget(window_started_at=0)
        for _ in range(MAX_UPDATES_PER_HOUR):
            self.assertTrue(budget.offer(snap, now=10))
        self.assertFalse(budget.offer(snap, now=10))
        self.assertEqual(budget.bytes_sent,
                         MAX_UPDATES_PER_HOUR * len(snap.payload()))
        self.assertTrue(budget.offer(snap, now=3700))  # next window


if __name__ == "__main__":
    unittest.main()
