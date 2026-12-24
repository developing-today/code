"""SHA-2 padding/IV and HKDF conformance tests (#27413)."""
import hashlib
import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "sha2_hkdf_vectors.py"
spec = importlib.util.spec_from_file_location("sha2_hkdf_vectors", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class Sha2HkdfVectorsTest(unittest.TestCase):
    def test_padding_boundaries_64_byte_blocks(self):
        # 55 bytes pads into one block; 56 spills to two.
        self.assertEqual(mod.padded_length(55, "sha256"), 64)
        self.assertEqual(mod.padded_length(56, "sha256"), 128)
        self.assertEqual(mod.padded_length(64, "sha256"), 128)
        self.assertEqual(mod.padded_length(119, "sha224"), 128)
        self.assertEqual(mod.padded_length(120, "sha224"), 192)

    def test_padding_boundaries_128_byte_blocks(self):
        self.assertEqual(mod.padded_length(111, "sha512"), 128)
        self.assertEqual(mod.padded_length(112, "sha512"), 256)
        self.assertEqual(mod.padded_length(128, "sha384"), 256)

    def test_padding_is_big_endian_length(self):
        padding = mod.make_padding(3, "sha256")
        self.assertEqual(padding[0], 0x80)
        self.assertEqual(int.from_bytes(padding[-8:], "big"), 24)
        padding512 = mod.make_padding(3, "sha512")
        self.assertEqual(int.from_bytes(padding512[-16:], "big"), 24)

    def test_all_variants_padding_checks_pass(self):
        for variant in ("sha224", "sha256", "sha384", "sha512"):
            self.assertEqual(mod.check_padding(variant), [], variant)

    def test_distinct_ivs(self):
        self.assertEqual(mod.check_initial_values(), [])
        self.assertNotEqual(mod.INITIAL_VALUES["sha224"],
                            mod.INITIAL_VALUES["sha256"])
        self.assertNotEqual(mod.INITIAL_VALUES["sha384"],
                            mod.INITIAL_VALUES["sha512"])

    def test_abc_digests(self):
        self.assertEqual(mod.check_abc_digests(), [])
        self.assertEqual(
            hashlib.sha224(b"abc").hexdigest(), mod.ABC_DIGESTS["sha224"])

    def test_hkdf_rfc5869_case1(self):
        self.assertEqual(mod.check_hkdf_case1(), [])

    def test_hkdf_limits_and_empty_salt(self):
        with self.assertRaises(ValueError):
            mod.hkdf_expand(b"\x00" * 32, b"", 255 * 32 + 1)
        prk = mod.hkdf_extract(b"", b"ikm")
        self.assertEqual(len(prk), 32)
        self.assertEqual(mod.check_all(), [])


if __name__ == "__main__":
    unittest.main()
