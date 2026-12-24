import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from ws_permessage_deflate import (DeflateError, audit_endpoint,
                                  check_decompressed,
                                  effective_window_bytes, parse_params,
                                  validate_frame, window_bits)


class WsDeflateTests(unittest.TestCase):
    def test_rsv1_data_frame_ok(self):
        validate_frame(0xC1, negotiated=True)
        validate_frame(0xC2, negotiated=True)
        validate_frame(0x81, negotiated=False)

    def test_rsv1_control_and_continuation_rejected(self):
        for byte in (0xC8, 0xC9, 0xCA, 0xC0):
            with self.assertRaises(DeflateError):
                validate_frame(byte, negotiated=True)

    def test_rsv1_unnegotiated_and_rsv23(self):
        with self.assertRaises(DeflateError):
            validate_frame(0xC1, negotiated=False)
        with self.assertRaises(DeflateError):
            validate_frame(0xA1, negotiated=True)
        with self.assertRaises(DeflateError):
            validate_frame(0x91, negotiated=True)

    def test_parse_params(self):
        p = parse_params("permessage-deflate; server_no_context_takeover; "
                         "client_max_window_bits=12")
        self.assertIn("server_no_context_takeover", p)
        self.assertEqual(window_bits(p, "client"), 12)
        self.assertIsNone(window_bits(p, "server"))

    def test_window_bits_bounds(self):
        for raw in ("7", "16", "x"):
            with self.assertRaises(DeflateError):
                window_bits({"server_max_window_bits": raw}, "server")

    def test_effective_window(self):
        self.assertEqual(effective_window_bytes(15, True), 0)
        self.assertEqual(effective_window_bytes(15, False), 32768)
        self.assertEqual(effective_window_bytes(8, False), 512)
        self.assertEqual(effective_window_bytes(None, False), 32768)

    def test_audit_high_fanout(self):
        good = {"permessage_deflate":
                "permessage-deflate; server_no_context_takeover; "
                "client_max_window_bits=12",
                "high_fanout": True, "max_connections": 1000,
                "memory_cap_bytes": 1 << 30,
                "max_decompressed_bytes": 1 << 20}
        self.assertEqual(audit_endpoint(good), [])
        bad = dict(good, permessage_deflate="permessage-deflate")
        self.assertEqual(len(audit_endpoint(bad)), 2)
        capped = dict(good, permessage_deflate="permessage-deflate",
                      high_fanout=False, memory_cap_bytes=1000)
        self.assertTrue(any("exceeds memory cap" in f
                            for f in audit_endpoint(capped)))

    def test_decompressed_caps(self):
        check_decompressed(1000, 50000)
        with self.assertRaises(DeflateError):
            check_decompressed(1000, 10_000_000, max_bytes=1 << 20)
        with self.assertRaises(DeflateError):
            check_decompressed(10, 100000)


if __name__ == "__main__":
    unittest.main()
