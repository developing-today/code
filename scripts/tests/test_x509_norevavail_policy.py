import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from x509_norevavail_policy import NO_REV_AVAIL_OID, evaluate_certificate


def cert(**over):
    base = {
        "is_ca": False,
        "validity_days": 6,
        "extensions": [{"oid": NO_REV_AVAIL_OID, "critical": False}],
        "has_crl_distribution_points": False,
        "has_ocsp_aia": False,
    }
    base.update(over)
    return base


class NoRevAvailPolicyTest(unittest.TestCase):
    def test_short_lived_leaf_accepted(self):
        self.assertEqual(
            evaluate_certificate(cert())["decision"], "accept_without_revocation_check"
        )

    def test_no_extension_requires_check(self):
        self.assertEqual(
            evaluate_certificate(cert(extensions=[]))["decision"],
            "require_revocation_check",
        )

    def test_ca_rejected(self):
        self.assertEqual(evaluate_certificate(cert(is_ca=True))["decision"], "reject")

    def test_crl_pointer_rejected(self):
        self.assertEqual(
            evaluate_certificate(cert(has_crl_distribution_points=True))["decision"],
            "reject",
        )

    def test_ocsp_pointer_rejected(self):
        self.assertEqual(
            evaluate_certificate(cert(has_ocsp_aia=True))["decision"], "reject"
        )

    def test_long_validity_rejected(self):
        self.assertEqual(
            evaluate_certificate(cert(validity_days=90))["decision"], "reject"
        )

    def test_critical_rejected(self):
        ext = [{"oid": NO_REV_AVAIL_OID, "critical": True}]
        self.assertEqual(
            evaluate_certificate(cert(extensions=ext))["decision"], "reject"
        )

    def test_missing_validity_rejected(self):
        self.assertEqual(
            evaluate_certificate(cert(validity_days=None))["decision"], "reject"
        )


if __name__ == "__main__":
    unittest.main()
