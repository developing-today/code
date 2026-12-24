import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from cms_kem_recipient_audit import audit_inventory, validate_kem_recipient  # noqa: E402

GOOD = {
    "version": 0,
    "rid": "skid:01",
    "kem": "id-alg-ml-kem-768",
    "kemct": b"\x00" * 1088,
    "kem_ciphertext_length": 1088,
    "kdf": "id-hkdf-with-sha256",
    "kek_length": 32,
    "key_wrap_algorithm": "id-aes256-wrap",
    "encrypted_key": b"\x01" * 40,
}


class TestKemRecipient(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate_kem_recipient(GOOD), [])

    def test_kek_length_mismatch_rejected(self):
        f = validate_kem_recipient(dict(GOOD, kek_length=16))
        self.assertTrue(any("kekLength 16" in x for x in f), f)

    def test_kek_length_zero_and_bool(self):
        self.assertTrue(validate_kem_recipient(dict(GOOD, kek_length=0)))
        self.assertTrue(validate_kem_recipient(dict(GOOD, kek_length=True)))

    def test_version_must_be_zero(self):
        self.assertTrue(validate_kem_recipient(dict(GOOD, version=2)))

    def test_missing_fields(self):
        f = validate_kem_recipient(dict(GOOD, rid=None, encrypted_key=None))
        self.assertEqual(len([x for x in f if "missing" in x]), 2)

    def test_unknown_wrap_unverifiable(self):
        self.assertTrue(validate_kem_recipient(dict(GOOD, key_wrap_algorithm="id-x")))

    def test_kemct_length_checked(self):
        self.assertTrue(validate_kem_recipient(dict(GOOD, kemct=b"\x00" * 10)))

    def test_inventory_dispositions(self):
        self.assertFalse(
            audit_inventory(["x509-cert", "ml-kem", "hpke"])["cms_present"]
        )
        self.assertTrue(audit_inventory(["cms", "x509-cert"])["cms_present"])
        self.assertIn("no-action", audit_inventory([])["disposition"])


if __name__ == "__main__":
    unittest.main()
