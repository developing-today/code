import os
import sys
import unittest
from datetime import datetime, timezone

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from x509_norevavail_policy import evaluate, NOREVAVAIL_OID  # noqa: E402

NOW = datetime(2026, 12, 24, tzinfo=timezone.utc)


def cert(**kw):
    base = {
        "is_ca": False,
        "not_before": "2026-12-24T00:00:00Z",
        "not_after": "2026-12-30T00:00:00Z",
        "extensions": [{"oid": NOREVAVAIL_OID, "critical": False,
                        "value": None}],
        "has_crl_dp": False, "has_ocsp": False,
    }
    base.update(kw)
    return base


class TestPolicy(unittest.TestCase):
    def test_short_lived_leaf_accepted_revocation_waived(self):
        r = evaluate(cert(), now=NOW)
        self.assertEqual(r["decision"], "accept")
        self.assertFalse(r["revocation_check_required"])

    def test_ca_rejected(self):
        self.assertEqual(evaluate(cert(is_ca=True), now=NOW)["decision"],
                         "reject")

    def test_crl_contradiction_rejected(self):
        self.assertEqual(evaluate(cert(has_crl_dp=True), now=NOW)["decision"],
                         "reject")

    def test_ocsp_contradiction_rejected(self):
        self.assertEqual(evaluate(cert(has_ocsp=True), now=NOW)["decision"],
                         "reject")

    def test_long_lived_cannot_opt_out(self):
        r = evaluate(cert(not_after="2027-12-24T00:00:00Z"), now=NOW)
        self.assertEqual(r["decision"], "reject")

    def test_critical_extension_rejected(self):
        r = evaluate(cert(extensions=[{"oid": NOREVAVAIL_OID,
                                       "critical": True, "value": None}]),
                     now=NOW)
        self.assertEqual(r["decision"], "reject")

    def test_without_extension_revocation_required(self):
        r = evaluate(cert(extensions=[], has_ocsp=True), now=NOW)
        self.assertEqual(r["decision"], "accept")
        self.assertTrue(r["revocation_check_required"])

    def test_expired_rejected(self):
        r = evaluate(cert(not_before="2026-12-01T00:00:00Z",
                          not_after="2026-12-07T00:00:00Z"), now=NOW)
        self.assertEqual(r["decision"], "reject")


if __name__ == "__main__":
    unittest.main()
