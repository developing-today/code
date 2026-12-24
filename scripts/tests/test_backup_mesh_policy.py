import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from backup_mesh_policy import (
    MeshError, database_status, deleted_db_status, leg_record,
    mesh_status, storage_decision)

class T(unittest.TestCase):
    def test_cycle_states(self):
        self.assertEqual(database_status("a", 3)["state"], "fresh")
        self.assertEqual(database_status("a", 10)["state"], "due")
        self.assertEqual(database_status("a", 15)["state"], "due")
        self.assertEqual(
            database_status("a", 16)["state"], "overdue")
    def test_never_and_past_pitr(self):
        never = database_status("a", None)
        self.assertEqual(never["state"], "never")
        self.assertIn("never-backed-up", never["findings"])
        old = database_status("a", 31)
        self.assertIn("past-pitr-window-restic-is-protection",
                      old["findings"])
    def test_delete_protection_finding(self):
        rec = database_status("a", 3, delete_protection=False)
        self.assertIn("delete-protection-off", rec["findings"])
        with self.assertRaises(MeshError):
            database_status("a", -1)
    def test_deleted_window(self):
        self.assertTrue(deleted_db_status(5)["resurrectable"])
        self.assertFalse(deleted_db_status(6)["resurrectable"])
    def test_failed_leg_at_risk(self):
        leg = leg_record("drive", False, writer="cold-store",
                         verified=True)
        self.assertIn("leg-failed-at-risk", leg["findings"])
        self.assertFalse(leg["sound"])
    def test_unidentified_writer_unverified(self):
        leg = leg_record("laptop", True)
        self.assertIn("writer-unidentified", leg["findings"])
        self.assertIn("unverified-copy", leg["findings"])
        with self.assertRaises(MeshError):
            leg_record("usb", True)
    def test_mesh_sound_needs_two_legs(self):
        dbs = [{"name": "a", "age_days": 3}]
        one = mesh_status(dbs, [{"leg": "r2", "ok": True,
                                 "writer": "w", "verified": True}])
        self.assertFalse(one["sound"])
        self.assertIn("fewer-than-two-sound-legs", one["findings"])
        two = mesh_status(dbs, [
            {"leg": "r2", "ok": True, "writer": "w",
             "verified": True},
            {"leg": "drive", "ok": True, "writer": "w",
             "verified": True}])
        self.assertTrue(two["sound"])
    def test_mesh_oldest_and_storage_wall(self):
        mesh = mesh_status(
            [{"name": "a", "age_days": 3},
             {"name": "b", "age_days": None}], [])
        self.assertEqual(mesh["never_backed_up"], ["b"])
        self.assertEqual(mesh["oldest_age_days"], 3)
        self.assertFalse(storage_decision(25, 24)["fits"])
        self.assertTrue(storage_decision(24, 24)["fits"])

if __name__ == "__main__":
    unittest.main()
