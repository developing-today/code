import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from hosted_world_migration_plan import (
    join_session,
    plan_migration,
    replica_write_allowed,
)

KW = dict(replica_lag_s=5, checksum_ok=True, dest_attested=True, backup_ok=True)


class T(unittest.TestCase):
    def test_allowed(self):
        self.assertTrue(plan_migration("laptop", "home", **KW)["allowed"])

    def test_lag_blocks(self):
        self.assertIn(
            "replica_lag_over_bound",
            plan_migration("laptop", "home", **{**KW, "replica_lag_s": 99})["blockers"],
        )

    def test_public_needs_attest_backup(self):
        b = plan_migration(
            "home", "public", **{**KW, "dest_attested": False, "backup_ok": False}
        )["blockers"]
        self.assertEqual(len(b), 2)

    def test_checksum_and_encryption(self):
        b = plan_migration(
            "laptop", "home", **{**KW, "checksum_ok": False}, encrypted_transfer=False
        )["blockers"]
        self.assertEqual(len(b), 2)

    def test_same_host_refused(self):
        self.assertRaises(ValueError, plan_migration, "home", "home", **KW)

    def test_replica_no_writes(self):
        self.assertFalse(replica_write_allowed("read_replica"))
        self.assertTrue(replica_write_allowed("primary"))

    def test_epoch_fencing(self):
        self.assertFalse(join_session(1, 2)["joined"])
        self.assertFalse(join_session(3, 2)["joined"])
        self.assertTrue(join_session(2, 2)["joined"])


if __name__ == "__main__":
    unittest.main()
