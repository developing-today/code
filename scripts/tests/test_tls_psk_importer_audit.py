import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from tls_psk_importer_audit import audit  # noqa: E402


def cfg(**kw):
    base = {
        "external_identity": "device-42",
        "context": {"role": "client", "identity": "device-42"},
        "target_protocol": 0x0304, "target_kdf": "hkdf-sha256",
        "binder_label": "imp binder", "psk_bits": 256,
    }
    base.update(kw)
    return base


def codes(findings):
    return {f["code"] for f in findings}


class TestAudit(unittest.TestCase):
    def test_clean_config(self):
        self.assertEqual(audit([cfg()]), [])

    def test_tls12_target_rejected(self):
        self.assertIn("target-protocol",
                      codes(audit([cfg(target_protocol=0x0303)])))

    def test_dtls12_target_rejected(self):
        self.assertIn("target-protocol",
                      codes(audit([cfg(target_protocol="dtls1.2")])))

    def test_ext_binder_breaks_separation(self):
        self.assertIn("binder-separation",
                      codes(audit([cfg(binder_label="ext binder")])))

    def test_empty_context_rejected(self):
        self.assertIn("context-empty", codes(audit([cfg(context={})])))

    def test_secret_in_context_rejected(self):
        bad = cfg(context={"role": "client", "identity": "d",
                           "psk": "hunter2"})
        self.assertIn("context-cleartext-secret", codes(audit([bad])))

    def test_weak_psk_and_bad_kdf(self):
        f = audit([cfg(psk_bits=64, target_kdf="hkdf-sha1")])
        self.assertTrue({"psk-strength", "target-kdf"} <= codes(f))

    def test_missing_role_binding(self):
        f = audit([cfg(context={"identity": "device-42"})])
        self.assertIn("context-binding", codes(f))


if __name__ == "__main__":
    unittest.main()
