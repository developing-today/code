import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from fleet_ca_issuer_lifecycle_guard import evaluate

OK = {
    "production_ca": False,
    "vault_writes": False,
    "production_rotations": False,
    "independent_ab_partitions": True,
    "renew_rotate_conflated": False,
    "aia_issuer_correct": True,
    "explicit_chains_distributed": True,
    "cdp_embedded": True,
    "signed_crl_exists": True,
    "ocsp_url_embedded": False,
    "ocsp_service_functional": False,
    "cross_sign_claims_algorithm_support": False,
    "private_naming_claims_public_trust": False,
    "publication_manifest_schema": True,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_partitions(self):
        self.assertIn(
            "issuer-partitions-not-independent",
            evaluate(dict(OK, independent_ab_partitions=False)),
        )

    def test_renew(self):
        self.assertIn(
            "renew-rotate-conflated", evaluate(dict(OK, renew_rotate_conflated=True))
        )

    def test_aia(self):
        self.assertIn(
            "aia-not-issuer-correct", evaluate(dict(OK, aia_issuer_correct=False))
        )

    def test_cdp(self):
        self.assertIn(
            "cdp-before-signed-crl-exists", evaluate(dict(OK, signed_crl_exists=False))
        )

    def test_ocsp(self):
        self.assertIn(
            "ocsp-url-without-functional-service",
            evaluate(dict(OK, ocsp_url_embedded=True)),
        )

    def test_cross(self):
        self.assertIn(
            "cross-sign-claims-algorithm-support",
            evaluate(dict(OK, cross_sign_claims_algorithm_support=True)),
        )

    def test_trust(self):
        self.assertIn(
            "private-naming-claims-public-trust",
            evaluate(dict(OK, private_naming_claims_public_trust=True)),
        )


if __name__ == "__main__":
    unittest.main()
