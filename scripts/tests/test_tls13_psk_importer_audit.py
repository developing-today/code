import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tls13_psk_importer_audit import audit_psk_config

GOOD = {
    "identity": "svc-a",
    "target_protocol": "tls1.3",
    "binder_label": "imp binder",
    "hash": "sha256",
    "context": {"role": "client", "peer": "svc-b"},
}


class PskImporterAuditTest(unittest.TestCase):
    def test_good_entry_ok(self):
        self.assertTrue(audit_psk_config([GOOD])["ok"])

    def test_tls12_target_flagged(self):
        bad = dict(GOOD, target_protocol="tls1.2")
        result = audit_psk_config([bad])
        self.assertFalse(result["ok"])
        self.assertTrue(any("1.3" in f for f in result["findings"]))

    def test_res_binder_label_flagged(self):
        bad = dict(GOOD, binder_label="res binder")
        self.assertFalse(audit_psk_config([bad])["ok"])

    def test_weak_hash_flagged(self):
        bad = dict(GOOD, hash="sha1")
        self.assertFalse(audit_psk_config([bad])["ok"])

    def test_empty_context_flagged(self):
        bad = dict(GOOD, context={})
        self.assertFalse(audit_psk_config([bad])["ok"])

    def test_sensitive_context_key_flagged(self):
        bad = dict(GOOD, context={"password": "hunter2"})
        self.assertFalse(audit_psk_config([bad])["ok"])

    def test_blob_context_value_flagged(self):
        bad = dict(GOOD, context={"role": "A" * 64})
        self.assertFalse(audit_psk_config([bad])["ok"])

    def test_duplicate_identity_flagged(self):
        self.assertFalse(audit_psk_config([GOOD, dict(GOOD)])["ok"])


if __name__ == "__main__":
    unittest.main()
