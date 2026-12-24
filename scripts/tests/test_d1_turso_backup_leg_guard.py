import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from d1_turso_backup_leg_guard import audit, due, home_name

GOOD = {
    "d1": "fleet-queue-backup",
    "home": "d1-backup-fleet-queue-backup",
    "cadence_days": 7,
    "replace": "wholesale",
    "failed_import_keeps_previous": True,
    "live_read_path": False,
    "secret_values": False,
    "schedule_registry_row": True,
}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(audit(GOOD), [])

    def test_home_name(self):
        self.assertEqual(home_name("x"), "d1-backup-x")

    def test_home_name_bad(self):
        with self.assertRaises(ValueError):
            home_name("a/b")

    def test_cadence(self):
        self.assertTrue(audit(dict(GOOD, cadence_days=1)))

    def test_wholesale(self):
        self.assertTrue(audit(dict(GOOD, replace="merge")))

    def test_failed_import(self):
        self.assertTrue(audit(dict(GOOD, failed_import_keeps_previous=False)))

    def test_never_live_read(self):
        self.assertTrue(audit(dict(GOOD, live_read_path=True)))

    def test_secrets_and_registry_and_due(self):
        self.assertEqual(
            len(audit(dict(GOOD, secret_values=True, schedule_registry_row=False))), 2
        )
        self.assertTrue(due(last_export_day=10, today=17))
        self.assertFalse(due(last_export_day=10, today=16))


if __name__ == "__main__":
    unittest.main()
