import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import pg_checksums_guard as g


class ChecksumsGuardTest(unittest.TestCase):
    def test_enable_syncfs_plan(self):
        argv, findings = g.plan_step(
            "enable", server_running=False, data_dir="/data",
            sync_method="syncfs")
        self.assertEqual(findings, [])
        self.assertIn("--sync-method=syncfs", argv)

    def test_running_server_refused(self):
        argv, findings = g.plan_step(
            "check", server_running=True, data_dir="/data")
        self.assertIsNone(argv)
        self.assertTrue(any("offline-only" in f for f in findings))

    def test_sync_method_with_check_flagged(self):
        _, findings = g.plan_step(
            "check", server_running=False, data_dir="/data",
            sync_method="syncfs")
        self.assertTrue(any("--enable/--disable only" in f for f in findings))

    def test_no_sync_enable_flagged(self):
        _, findings = g.plan_step(
            "enable", server_running=False, data_dir="/data", no_sync=True)
        self.assertTrue(any("--no-sync" in f for f in findings))

    def test_restored_backup_needs_verifybackup(self):
        _, findings = g.plan_step(
            "check", server_running=False, data_dir="/data",
            source="restored-backup")
        self.assertTrue(any("pg_verifybackup" in f for f in findings))
        argv, findings = g.plan_step(
            "check", server_running=False, data_dir="/data",
            source="restored-backup", verifybackup=True)
        self.assertEqual(findings, [])
        self.assertIsNotNone(argv)

    def test_unknown_mode(self):
        argv, findings = g.plan_step(
            "verify", server_running=False, data_dir="/data")
        self.assertIsNone(argv)
        self.assertTrue(findings)

    def test_standby_plan_enables_then_checks(self):
        steps = g.standby_automation_plan(
            data_dir="/data", checksums_enabled=False)
        self.assertEqual(len(steps), 2)
        self.assertIn("--enable", steps[0])
        self.assertIn("--check", steps[1])

    def test_standby_plan_check_only_when_enabled(self):
        steps = g.standby_automation_plan(
            data_dir="/data", checksums_enabled=True)
        self.assertEqual(len(steps), 1)
        self.assertIn("--check", steps[0])


if __name__ == "__main__":
    unittest.main()
