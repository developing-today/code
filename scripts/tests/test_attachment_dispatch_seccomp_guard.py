import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from attachment_dispatch_seccomp_guard import Record, validate


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(validate([Record("a")]), [])

    def test_0_live_verb_wired(self):
        self.assertTrue(validate([Record("a", live_verb_wired=False)]))

    def test_1_migration_applied(self):
        self.assertTrue(validate([Record("a", migration_applied=False)]))

    def test_2_registry_persisted(self):
        self.assertTrue(validate([Record("a", registry_persisted=False)]))

    def test_3_seccomp_confined(self):
        self.assertTrue(validate([Record("a", seccomp_confined=False)]))

    def test_4_no_new_privs(self):
        self.assertTrue(validate([Record("a", no_new_privs=False)]))

    def test_5_syscall_allowlist(self):
        self.assertTrue(validate([Record("a", syscall_allowlist=False)]))

    def test_6_dispatch_audited(self):
        self.assertTrue(validate([Record("a", dispatch_audited=False)]))


if __name__ == "__main__":
    unittest.main()
