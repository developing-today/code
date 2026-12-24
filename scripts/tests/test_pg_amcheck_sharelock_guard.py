import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pg_amcheck_sharelock_guard import audit


class T(unittest.TestCase):
    def test_standby_parent_ok(self):
        self.assertEqual(
            [],
            audit(
                {
                    "target_role": "standby",
                    "commands": ["SELECT bt_index_parent_check('i')"],
                    "lock_timeout_set": True,
                }
            ),
        )

    def test_primary_parent_no_window(self):
        f = audit(
            {
                "target_role": "primary",
                "commands": ["pg_amcheck --parent-check db"],
                "lock_timeout_set": True,
            }
        )
        self.assertTrue(any("ShareLock" in x for x in f))

    def test_primary_window_dml_not_quiesced(self):
        f = audit(
            {
                "target_role": "primary",
                "maintenance_window": True,
                "commands": ["SELECT bt_index_parent_check('i')"],
                "lock_timeout_set": True,
            }
        )
        self.assertTrue(any("not quiesced" in x for x in f))

    def test_primary_heapallindexed(self):
        f = audit(
            {"target_role": "primary", "commands": ["SELECT bt_index_check('i')"]}
        )
        self.assertTrue(any("heapallindexed" in x for x in f))
        self.assertEqual(
            [],
            audit(
                {
                    "target_role": "primary",
                    "commands": ["SELECT bt_index_check('i', heapallindexed := true)"],
                }
            ),
        )

    def test_os_upgrade_collation(self):
        f = audit(
            {
                "target_role": "standby",
                "os_upgraded": True,
                "commands": ["SELECT bt_index_check('i')"],
            }
        )
        self.assertTrue(any("collation" in x for x in f))

    def test_unknown_role(self):
        f = audit({"commands": ["SELECT 1"]})
        self.assertTrue(any("unknown" in x for x in f))

    def test_lock_timeout(self):
        f = audit(
            {"target_role": "standby", "commands": ["pg_amcheck --parent-check db"]}
        )
        self.assertTrue(any("lock_timeout" in x for x in f))

    def test_default_primary(self):
        f = audit(
            {
                "target_role": "standby",
                "runs_on_primary_by_default": True,
                "commands": ["SELECT bt_index_check('i')"],
            }
        )
        self.assertTrue(any("defaults to primary" in x for x in f))


if __name__ == "__main__":
    unittest.main()
