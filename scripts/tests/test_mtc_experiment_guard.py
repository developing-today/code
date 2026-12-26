import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from mtc_experiment_guard import audit_experiment, audit_size_claim

OK = {
    "controls_issuers": True,
    "controls_verifier_rollout": True,
    "standalone_fallback": True,
    "fresh_landmarks_required": True,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(audit_experiment(OK), [])

    def test_v1_dependency(self):
        self.assertTrue(audit_experiment({**OK, "v1_dependency": True}))

    def test_baseline(self):
        self.assertTrue(audit_experiment({**OK, "ca_baseline": "ECDSA"}))

    def test_uncontrolled(self):
        self.assertTrue(audit_experiment({**OK, "controls_issuers": False}))

    def test_production(self):
        self.assertTrue(audit_experiment({**OK, "production_ca": True}))

    def test_leaf_key_claim(self):
        self.assertTrue(audit_experiment({**OK, "claims_removes_leaf_key": True}))

    def test_no_fallback(self):
        self.assertTrue(audit_experiment({**OK, "standalone_fallback": False}))

    def test_size_claims(self):
        self.assertTrue(
            audit_size_claim(
                {"proof_bytes": 736, "presented_as_certificate_bytes": True}
            )
        )
        self.assertTrue(
            audit_size_claim({"comparison": "classical", "claimed_vs_mldsa44": True})
        )
        self.assertEqual(audit_size_claim({}), [])


if __name__ == "__main__":
    unittest.main()
