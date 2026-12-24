import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tls_padding21 import (HEADER_LEN, PAD_TARGET, PaddingError,
                           build_padding, needed_payload_len,
                           parse_extensions,
                           validate_client_extensions,
                           validate_ech_padding,
                           validate_server_extensions)


class TlsPadding21Tests(unittest.TestCase):
    def test_build_zero_filled_with_header(self):
        ext = build_padding(10)
        self.assertEqual(len(ext), HEADER_LEN + 10)
        self.assertEqual(ext[:2], (21).to_bytes(2, "big"))
        self.assertEqual(ext[2:4], (10).to_bytes(2, "big"))
        self.assertFalse(any(ext[HEADER_LEN:]))

    def test_needed_payload_header_accounting(self):
        self.assertEqual(300 + HEADER_LEN + needed_payload_len(300),
                         PAD_TARGET)
        self.assertEqual(needed_payload_len(508), 0)
        self.assertEqual(needed_payload_len(509), 0)
        self.assertIsNone(needed_payload_len(255))
        self.assertIsNone(needed_payload_len(512))
        self.assertIsNone(needed_payload_len(1024))

    def test_client_hello_padded_to_target_ok(self):
        ext = build_padding(needed_payload_len(300))
        self.assertTrue(validate_client_extensions(ext, hello_len=300))

    def test_missing_or_short_padding_rejected(self):
        with self.assertRaises(PaddingError):
            validate_client_extensions(b"", hello_len=300)
        with self.assertRaises(PaddingError):
            validate_client_extensions(build_padding(10),
                                       hello_len=300)

    def test_nonzero_padding_rejected(self):
        covert = (21).to_bytes(2, "big") + (3).to_bytes(2, "big") \
            + b"\x00\x01\x00"
        with self.assertRaises(PaddingError):
            validate_client_extensions(covert)

    def test_duplicate_and_truncated_rejected(self):
        with self.assertRaises(PaddingError):
            validate_client_extensions(build_padding(0)
                                       + build_padding(0))
        with self.assertRaises(PaddingError):
            parse_extensions(b"\x00\x15\x00")
        with self.assertRaises(PaddingError):
            parse_extensions(b"\x00\x15\x00\x05\x00\x00")

    def test_server_must_not_echo_padding(self):
        with self.assertRaises(PaddingError):
            validate_server_extensions(build_padding(0))
        other = (43).to_bytes(2, "big") + (2).to_bytes(2, "big") \
            + b"\x03\x04"
        self.assertTrue(validate_server_extensions(other))

    def test_ech_length_hiding(self):
        ext = build_padding(100)
        self.assertTrue(validate_ech_padding(
            ext, outer_len=400, target_len=504))
        with self.assertRaises(PaddingError):
            validate_ech_padding(ext, outer_len=400, target_len=600)
        with self.assertRaises(PaddingError):
            build_padding(-1)
        with self.assertRaises(PaddingError):
            build_padding(0x10000)


if __name__ == "__main__":
    unittest.main()
