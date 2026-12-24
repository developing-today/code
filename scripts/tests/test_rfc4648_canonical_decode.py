import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rfc4648_canonical_decode import audit_token, is_canonical, strict_decode


class CanonicalDecodeTest(unittest.TestCase):
    def test_canonical_base64url_round_trip(self):
        # "hello?" -> aGVsbG8_ in base64url, aGVsbG8/ in base64.
        self.assertEqual(b"hello?", strict_decode("aGVsbG8_", "base64url"))
        self.assertEqual(b"hello?", strict_decode("aGVsbG8/", "base64"))
        self.assertEqual(b"f", strict_decode("Zg==", "base64"))

    def test_mixed_alphabets_rejected(self):
        with self.assertRaises(ValueError):
            strict_decode("aGVsbG8/", "base64url")
        with self.assertRaises(ValueError):
            strict_decode("aGVsbG8_", "base64")

    def test_nonzero_pad_bits_rejected(self):
        # "Zh==" decodes leniently to b"f" but the pad bits are 0001.
        with self.assertRaises(ValueError):
            strict_decode("Zh==", "base64")
        # "Zm8=" is canonical for b"fo" (last char low 2 bits zero);
        # "Zm9=" and "Zm+=" carry non-zero pad bits.
        self.assertEqual(b"fo", strict_decode("Zm8=", "base64"))
        with self.assertRaises(ValueError):
            strict_decode("Zm9=", "base64")
        with self.assertRaises(ValueError):
            strict_decode("Zm+=", "base64")

    def test_whitespace_and_non_alphabet_rejected(self):
        for bad in ("Zg==\n", "Z g==", "Zg== ", "Z*=="):
            with self.assertRaises(ValueError):
                strict_decode(bad, "base64")

    def test_padding_rules(self):
        with self.assertRaises(ValueError):
            strict_decode("Zg", "base64")  # missing padding
        self.assertEqual(
            b"f",
            strict_decode("Zg", "base64", allow_missing_padding=True),
        )
        with self.assertRaises(ValueError):
            strict_decode("Zg=", "base64")  # wrong padding count
        with self.assertRaises(ValueError):
            strict_decode("Z=g=", "base64")  # padding in middle
        with self.assertRaises(ValueError):
            strict_decode("Z", "base64")  # impossible length

    def test_base32_canonical_and_pad_bits(self):
        self.assertEqual(b"f", strict_decode("MY======", "base32"))
        self.assertEqual(b"fo", strict_decode("MZXQ====", "base32"))
        # MZ====== has non-zero pad bits for a one-byte value.
        with self.assertRaises(ValueError):
            strict_decode("MZ======", "base32")
        # Lowercase is not the RFC 4648 base32 alphabet.
        with self.assertRaises(ValueError):
            strict_decode("my======", "base32")

    def test_base16_strict_case(self):
        self.assertEqual(b"\xde\xad", strict_decode("DEAD", "base16"))
        with self.assertRaises(ValueError):
            strict_decode("dead", "base16")
        with self.assertRaises(ValueError):
            strict_decode("DEA", "base16")

    def test_is_canonical_and_audit(self):
        self.assertTrue(is_canonical("aGVsbG8_", "base64url"))
        self.assertFalse(is_canonical("Zh==", "base64"))
        self.assertEqual([], audit_token("aGVsbG8_", "base64url"))
        findings = audit_token("Zh==", "base64")
        self.assertEqual("non-canonical-encoding", findings[0]["code"])


if __name__ == "__main__":
    unittest.main()
