import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from fleet_ca_ops_evidence_guard import evaluate, OK


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_help(self):
        self.assertIn(
            "no-help-json-schema", evaluate(dict(OK, **{"help_json_schema": False}))
        )

    def test_runbook(self):
        self.assertIn(
            "runbook-missing:crl-republishing",
            evaluate(dict(OK, **{"runbooks": ["reconciliation"]})),
        )

    def test_suite(self):
        self.assertIn("suite-missing:fuzz", evaluate(dict(OK, **{"suites": ["unit"]})))

    def test_validation(self):
        self.assertIn(
            "no-independent-validation",
            evaluate(dict(OK, **{"independent_crypto_validation": False})),
        )

    def test_pq(self):
        self.assertIn(
            "no-negative-pq-tests", evaluate(dict(OK, **{"negative_pq_tests": False}))
        )

    def test_receipts(self):
        self.assertIn(
            "receipts-not-idempotent-redacted",
            evaluate(dict(OK, **{"receipts_idempotent_redacted": False})),
        )

    def test_claims(self):
        self.assertIn(
            "untraced-doc-claims", evaluate(dict(OK, **{"untraced_doc_claims": True}))
        )


if __name__ == "__main__":
    unittest.main()
