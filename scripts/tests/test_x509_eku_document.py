"""RFC 9336 document-signing EKU tests (#27087)."""
import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "x509_eku_document.py"
spec = importlib.util.spec_from_file_location("x509_eku_document", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class EkuDocumentTest(unittest.TestCase):
    def test_document_signing_accepted(self):
        r = mod.evaluate_document_signer([mod.DOCUMENT_SIGNING])
        self.assertTrue(r["accepted"])
        self.assertEqual(r["errors"], [])

    def test_email_protection_alone_rejected(self):
        r = mod.evaluate_document_signer([mod.EMAIL_PROTECTION])
        self.assertFalse(r["accepted"])

    def test_any_eku_rejected(self):
        r = mod.evaluate_document_signer([mod.ANY_EKU])
        self.assertFalse(r["accepted"])

    def test_absent_eku_rejected(self):
        self.assertFalse(mod.evaluate_document_signer(None)["accepted"])
        self.assertFalse(mod.evaluate_document_signer([])["accepted"])

    def test_legacy_migration_window_warns(self):
        r = mod.evaluate_document_signer(
            [mod.EMAIL_PROTECTION], allow_legacy=True
        )
        self.assertTrue(r["accepted"])
        self.assertTrue(r["warnings"])

    def test_legacy_alongside_document_signing_warns(self):
        r = mod.evaluate_document_signer(
            [mod.DOCUMENT_SIGNING, mod.ANY_EKU]
        )
        self.assertTrue(r["accepted"])
        self.assertTrue(r["warnings"])

    def test_oid_syntax(self):
        self.assertTrue(mod.valid_oid("1.3.6.1.5.5.7.3.36"))
        self.assertFalse(mod.valid_oid("3.1.2"))
        self.assertFalse(mod.valid_oid("1.40.2"))
        self.assertFalse(mod.valid_oid("1.3.x"))
        r = mod.evaluate_document_signer([mod.DOCUMENT_SIGNING, "bogus"])
        self.assertFalse(r["accepted"])


if __name__ == "__main__":
    unittest.main()
