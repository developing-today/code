import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from wearable_tile_policy import (
    GENERIC_LABEL,
    TileError,
    face,
    lifecycle_parity,
    make_snapshot,
    tap,
    update_budget,
)

ITEM = {
    "id": "id://item/1",
    "label": "Milk",
    "pinned_by_user": True,
    "reader": "drewry",
}


class T(unittest.TestCase):
    def test_snapshot_minimum(self):
        snap = make_snapshot(ITEM, 0)
        self.assertEqual(snap["id"], "id://item/1")
        with self.assertRaises(TileError):
            make_snapshot(dict(ITEM, pinned_by_user=False), 0)
        with self.assertRaises(TileError):
            make_snapshot(dict(ITEM, body="secret"), 0)

    def test_locked_face_generic(self):
        snap = make_snapshot(ITEM, 0)
        f = face(snap, locked=True, now=10)
        self.assertEqual(f["label"], GENERIC_LABEL)
        self.assertIsNone(f["item_id"])

    def test_unlocked_face_and_staleness(self):
        snap = make_snapshot(ITEM, 0, ttl=100)
        self.assertEqual(face(snap, locked=False, now=10)["label"], "Milk")
        stale = face(snap, locked=False, now=101)
        self.assertEqual(stale["label"], GENERIC_LABEL)
        self.assertTrue(stale["stale"])

    def test_tap_open_exact_item(self):
        snap = make_snapshot(ITEM, 0)
        r = tap(snap, now=10, authorized=True)
        self.assertEqual((r["action"], r["item_id"]), ("open", "id://item/1"))

    def test_revoked_at_most_auth_check(self):
        snap = make_snapshot(ITEM, 0)
        self.assertEqual(
            tap(snap, now=10, authorized=True, revoked=True)["action"],
            "authorization_check",
        )
        self.assertEqual(
            face(snap, locked=False, now=10, revoked=True)["label"], GENERIC_LABEL
        )

    def test_no_mutation_from_tile(self):
        snap = make_snapshot(ITEM, 0)
        self.assertEqual(
            tap(snap, now=10, authorized=True, mutation=True)["action"], "refused"
        )
        self.assertEqual(
            tap(snap, now=99999, authorized=True)["action"], "refresh_then_check"
        )

    def test_parity_and_budget(self):
        p = lifecycle_parity(
            {"refresh": "os", "evidence": "device"},
            {"refresh": "os", "evidence": "simulated"},
        )
        self.assertIn("refresh", p["matching"])
        self.assertEqual(p["simulated_only"], ["watchos"])
        self.assertTrue(update_budget(24, 200)["within_budget"])
        self.assertFalse(update_budget(100, 200)["within_budget"])


if __name__ == "__main__":
    unittest.main()
