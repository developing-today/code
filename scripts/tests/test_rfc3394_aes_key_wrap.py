"""RFC 3394 AES Key Wrap tests (#27451). Oracle: RFC 3394 section 4."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc3394_aes_key_wrap.py"
spec = importlib.util.spec_from_file_location("rfc3394_aes_key_wrap", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

KEK = bytes(range(32))
DATA = bytes.fromhex("00112233445566778899aabbccddeeff000102030405060708090a0b0c0d0e0f")
VECTORS = [
    (16, 16, "1fa68b0a8112b447aef34bd8fb5a7b829d3e862371d2cfe5"),
    (24, 16, "96778b25ae6ca435f92b5b97c050aed2468ab8a17ad84e5d"),
    (32, 16, "64e8c3f9ce0f5ba263e9777905818a2a93c8191e7d6e8ae7"),
    (24, 24, "031d33264e15d33268f24ec260743edce1c6c7ddee725a936ba814915c6762d2"),
    (32, 24, "a8f9bc1612c68b3ff6e6f4fbe30e71e4769c8b80a32cb8958cd5d17d6b254da1"),
    (
        32,
        32,
        "28c9f404c4b810f4cbccb35cfb87f8263f5786e2d80ed326cbc7f0e71a99f43b"
        "fb988b9b7a02dd21",
    ),
]


class KeyWrapTest(unittest.TestCase):
    def test_section4_vectors_wrap(self):
        for kek_len, data_len, expected in VECTORS:
            with self.subTest(kek=kek_len, data=data_len):
                self.assertEqual(
                    mod.wrap(KEK[:kek_len], DATA[:data_len]).hex(), expected
                )

    def test_section4_vectors_unwrap(self):
        for kek_len, data_len, wrapped in VECTORS:
            with self.subTest(kek=kek_len, data=data_len):
                self.assertEqual(
                    mod.unwrap(KEK[:kek_len], bytes.fromhex(wrapped)), DATA[:data_len]
                )

    def test_block_multiple_preconditions(self):
        for bad in (b"", b"\x00" * 8, b"\x00" * 15, b"\x00" * 17):
            with self.assertRaises(ValueError):
                mod.wrap(KEK[:16], bad)
        for bad in (b"", b"\x00" * 16, b"\x00" * 23, b"\x00" * 25):
            with self.assertRaises(ValueError):
                mod.unwrap(KEK[:16], bad)

    def test_bad_kek_lengths(self):
        with self.assertRaises(ValueError):
            mod.wrap(b"\x00" * 15, DATA[:16])

    def test_tampered_ciphertext_fails_closed(self):
        wrapped = bytearray(mod.wrap(KEK[:16], DATA[:16]))
        wrapped[-1] ^= 1
        with self.assertRaises(ValueError):
            mod.unwrap(KEK[:16], bytes(wrapped))

    def test_wrong_kek_fails_closed(self):
        wrapped = mod.wrap(KEK[:16], DATA[:16])
        with self.assertRaises(ValueError):
            mod.unwrap(bytes(range(16, 32)), wrapped)


if __name__ == "__main__":
    unittest.main()
