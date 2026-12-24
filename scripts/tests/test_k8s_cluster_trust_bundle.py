"""ClusterTrustBundle migration tests (#27162)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "k8s_cluster_trust_bundle.py"
spec = importlib.util.spec_from_file_location("k8s_cluster_trust_bundle", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)

PEM = "-----BEGIN CERTIFICATE-----\nTUlJQg==\n-----END CERTIFICATE-----\n"
BUNDLE = {
    "apiVersion": "certificates.k8s.io/v1",
    "kind": "ClusterTrustBundle",
    "spec": {"signerName": "example.com/ca", "trustAnchors": PEM},
}
VOLUME = {
    "projected": {
        "sources": [
            {"clusterTrustBundle": {"signerName": "example.com/ca", "path": "ca.pem"}}
        ]
    }
}


class ClusterTrustBundleTest(unittest.TestCase):
    def test_good_bundle_passes(self):
        self.assertEqual(mod.check_bundle(BUNDLE), [])

    def test_empty_pem_rejected(self):
        bad = {
            "apiVersion": mod.API_VERSION,
            "kind": "ClusterTrustBundle",
            "spec": {"trustAnchors": "  "},
        }
        self.assertTrue(any("PEM" in f for f in mod.check_bundle(bad)))
        self.assertEqual(mod.pem_anchor_count(""), 0)
        self.assertEqual(mod.pem_anchor_count(PEM), 1)

    def test_wrong_api_version(self):
        bad = dict(BUNDLE, apiVersion="certificates.k8s.io/v1beta1")
        self.assertTrue(mod.check_bundle(bad))

    def test_projected_volume(self):
        self.assertEqual(mod.check_projected_volume(VOLUME), [])
        self.assertTrue(mod.check_projected_volume({"projected": {"sources": []}}))

    def test_rbac_separation(self):
        mixed = [
            {
                "subject": "sa",
                "verbs": ["attest", "get"],
                "signerName": "example.com/ca",
            }
        ]
        self.assertTrue(any("separate" in f for f in mod.check_rbac_separation(mixed)))
        separate = [
            {
                "subject": "attester",
                "verbs": ["attest"],
                "signerName": "example.com/ca",
            },
            {"subject": "reader", "verbs": ["get", "list", "watch"]},
        ]
        self.assertEqual(mod.check_rbac_separation(separate), [])

    def test_attest_must_be_signer_linked(self):
        findings = mod.check_rbac_separation([{"subject": "sa", "verbs": ["attest"]}])
        self.assertTrue(any("signer-linked" in f for f in findings))

    def test_evaluate_migration(self):
        result = mod.evaluate_migration([BUNDLE], [VOLUME], [])
        self.assertTrue(result["migrate"])
        result = mod.evaluate_migration([], [], [])
        self.assertFalse(result["migrate"])
        self.assertTrue(result["blockers"])


if __name__ == "__main__":
    unittest.main()
