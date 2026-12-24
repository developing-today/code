import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bedside_guest_claim_guard import GuestClaim, validate


def claim(**kw):
    base = dict(claim_id="c1")
    base.update(kw)
    return GuestClaim(**base)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([claim()]), [])

    def test_named_distinct_parties(self):
        self.assertTrue(validate([claim(guest_store_id=" ")]))
        self.assertTrue(validate([claim(account_id="guest-1")]))

    def test_double_claim_collision(self):
        self.assertTrue(validate([claim(), claim(claim_id="c2", account_id="acct-2")]))

    def test_proof_of_possession(self):
        self.assertTrue(validate([claim(proof_of_possession=False)]))

    def test_preview_and_collision(self):
        self.assertTrue(validate([claim(preview_shown=False)]))
        self.assertTrue(validate([claim(collision_handled=False)]))

    def test_atomic_rollback_audit(self):
        self.assertTrue(validate([claim(atomic=False)]))
        self.assertTrue(validate([claim(rollback_on_failure=False)]))
        self.assertTrue(validate([claim(audit_event=False)]))

    def test_no_auto_link_by_email(self):
        self.assertTrue(validate([claim(auto_link_by_email=True)]))

    def test_link_needs_both_proofs(self):
        self.assertTrue(validate([claim(link_signins=True)]))
        self.assertEqual(
            validate([claim(link_signins=True, proof_of_both_identities=True)]), []
        )


if __name__ == "__main__":
    unittest.main()
