import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from host_trust_boundary_guard import Hire, validate


def make(**kw):
    base = dict(hire_id="h1")
    base.update(kw)
    return Hire(**base)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([make()]), [])

    def test_listed(self):
        self.assertTrue(validate([make(listed_in_registry=False)]))

    def test_separate_host(self):
        self.assertTrue(validate([make(hired_from_separate_host=False)]))

    def test_sealed_plaintext(self):
        self.assertTrue(
            validate([make(sealed_state_plaintext_on_operator_surface=True)])
        )

    def test_surfaces_distinct(self):
        self.assertTrue(validate([make(operator_and_owner_surfaces_distinct=False)]))

    def test_drained(self):
        self.assertTrue(validate([make(drained_before_replacement=False)]))

    def test_audit(self):
        self.assertTrue(validate([make(audit_continuity_recorded=False)]))

    def test_restore_only_replacement(self):
        self.assertTrue(
            validate([make(sealed_state_restored_only_to_replacement=False)])
        )


if __name__ == "__main__":
    unittest.main()
