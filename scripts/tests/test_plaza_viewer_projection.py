import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import plaza_viewer_projection as pv

RECS = [{"id": 1, "visibility": "public"},
        {"id": 2, "visibility": "secret", "owner": "a"},
        {"id": 3, "visibility": "seat", "owner": "b"},
        {"id": 4, "visibility": "role", "role": "gm"}]


class PlazaViewerTest(unittest.TestCase):
    def test_spectator_sees_public_only(self):
        self.assertEqual([r["id"] for r in pv.project(RECS, "spectator")], [1])

    def test_public_archive_sees_public_only(self):
        self.assertEqual(
            [r["id"] for r in pv.project(RECS, "public-archive")], [1])

    def test_seat_sees_own_secret_not_others(self):
        self.assertEqual([r["id"] for r in pv.project(RECS, {"seat": "a"})],
                         [1, 2])

    def test_role_sees_role_records(self):
        self.assertEqual([r["id"] for r in pv.project(RECS, {"role": "gm"})],
                         [1, 4])

    def test_negotiation_floor_v1(self):
        self.assertEqual(pv.negotiate([1], [2]), 1)
        self.assertNotIn("view_for", pv.entrypoints(1))
        self.assertIn("view_for", pv.entrypoints(2))

    def test_secret_redacted_and_seat_gated(self):
        s = pv.Secret("hunter2")
        self.assertNotIn("hunter2", repr(s) + str(s))
        self.assertEqual(s.reveal_for({"kind": "seat", "id": "a"}, "a"),
                         "hunter2")
        with self.assertRaises(PermissionError):
            s.reveal_for({"kind": "spectator"}, "a")

    def test_render_cache_key_shared_for_spectators(self):
        self.assertEqual(pv.render_cache_key(7, "spectator"), (7, "spectator"))
        self.assertEqual(pv.render_cache_key(7, {"seat": "a"}),
                         (7, "seat", "a"))


if __name__ == "__main__":
    unittest.main()
