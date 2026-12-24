import sys, unittest, pathlib

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "scripts"))
import adapter_conformance_guard as m


class T(unittest.TestCase):
    def test_self(self):
        m.self_check()

    def test_good(self):
        self.assertEqual(m.audit(m.good()) == [], True)

    def test_empty(self):
        self.assertEqual(m.audit({}) == [], False)

    def test_missing_fixture(self):
        self.assertEqual(
            m.audit({**m.good(), "golden_fixtures": ["command"]}) == [], False
        )

    def test_new_backend(self):
        self.assertEqual(m.audit({**m.good(), "new_backend": True}) == [], False)

    def test_unapproved_ci(self):
        self.assertEqual(
            m.audit({**m.good(), "ci_command_owner_approved": False}) == [], False
        )

    def test_no_rollback(self):
        self.assertEqual(m.audit({**m.good(), "rollback_tests": False}) == [], False)

    def test_live_claim_no_evidence(self):
        self.assertEqual(
            m.audit({**m.good(), "claims_live_acceptance": True}) == [], False
        )

    def test_impl_before_prereq(self):
        self.assertEqual(
            m.audit({**m.good(), "implementation_claimed": True}) == [], False
        )


if __name__ == "__main__":
    unittest.main()
