"""RFC 4493 AES-CMAC tests (#27482). Oracle: RFC 4493 section 4."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc4493_cmac.py"
spec = importlib.util.spec_from_file_location("rfc4493_cmac", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

KEY = bytes.fromhex("2b7e151628aed2a6abf7158809cf4f3c")
M16 = bytes.fromhex("6bc1bee22e409f96e93d7e117393172a")
M40 = M16 + bytes.fromhex("ae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411")
M64 = M40 + bytes.fromhex("e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710")


class CmacTest(unittest.TestCase):
    def test_aes128_known_vector(self):
        # FIPS-197 appendix B.
        key = bytes.fromhex("2b7e151628aed2a6abf7158809cf4f3c")
        plain = bytes.fromhex("3243f6a8885a308d313198a2e0370734")
        self.assertEqual(
            mod.aes128_encrypt_block(key, plain).hex(),
            "3925841d02dc09fbdc118597196a0b32",
        )

    def test_subkey_derivation(self):
        ell, k1, k2 = mod.subkeys(KEY)
        self.assertEqual(ell.hex(), "7df76b0c1ab899b33e42f047b91b546f")
        self.assertEqual(k1.hex(), "fbeed618357133667c85e08f7236a8de")
        self.assertEqual(k2.hex(), "f7ddac306ae266ccf90bc11ee46d513b")

    def test_double_both_msb_cases(self):
        # MSB clear: plain left shift, no reduction.
        self.assertEqual(mod._double(bytes(16)), bytes(16))
        self.assertEqual(
            mod._double(bytes.fromhex("40000000000000000000000000000000")).hex(),
            "80000000000000000000000000000000",
        )
        # MSB set: shift then XOR Rb (0x87) into the low byte.
        self.assertEqual(
            mod._double(bytes.fromhex("80000000000000000000000000000000")).hex(),
            "00000000000000000000000000000087",
        )

    def test_canonical_vectors(self):
        cases = [
            (b"", "bb1d6929e95937287fa37d129b756746"),
            (M16, "070a16b46b4d4144f79bdd9dd04a287c"),
            (M40, "dfa66747de9ae63030ca32611497c827"),
            (M64, "51f0bebf7e3b9d92fc49741779363cfe"),
        ]
        for message, expected in cases:
            with self.subTest(length=len(message)):
                self.assertEqual(mod.cmac(KEY, message).hex(), expected)

    def test_msb_first_truncation_invariants(self):
        tag = mod.cmac(KEY, M40)
        for length in range(1, 17):
            truncated = mod.truncate(tag, length)
            self.assertEqual(truncated, tag[:length])
            self.assertTrue(tag.startswith(truncated))
            self.assertTrue(mod.verify_truncated(KEY, M40, truncated))
        # A bit flip anywhere in the kept prefix fails verification.
        bad = bytes([tag[0] ^ 1]) + tag[1:8]
        self.assertFalse(mod.verify_truncated(KEY, M40, bad))
        self.assertFalse(mod.verify_truncated(KEY, M40, b""))
        with self.assertRaises(ValueError):
            mod.truncate(tag, 0)
        with self.assertRaises(ValueError):
            mod.truncate(tag, 17)


if __name__ == "__main__":
    unittest.main()
