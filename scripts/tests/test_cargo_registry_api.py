import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "cargo_registry_api.py"
spec = importlib.util.spec_from_file_location("cargo_registry_api", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


import struct


class FramingTest(unittest.TestCase):
    def test_round_trip_little_endian(self):
        frame = mod.frame_publish(b'{"name":"x"}', b"CRATE")
        self.assertEqual(frame[:4], struct.pack("<I", 12))
        self.assertEqual(mod.parse_publish_frame(frame),
                         (b'{"name":"x"}', b"CRATE"))

    def test_big_endian_prefix_rejected_as_truncated(self):
        bad = struct.pack(">I", 2) + b"{}" + struct.pack(">I", 1) + b"c"
        with self.assertRaises(ValueError):
            mod.parse_publish_frame(bad)

    def test_truncation_and_trailing_rejected(self):
        frame = mod.frame_publish(b"{}", b"c")
        with self.assertRaises(ValueError):
            mod.parse_publish_frame(frame[:-1])
        with self.assertRaises(ValueError):
            mod.parse_publish_frame(frame + b"x")
        with self.assertRaises(ValueError):
            mod.parse_publish_frame(b"\x01\x00")


class ResponseAndAuthTest(unittest.TestCase):
    def test_ok_response(self):
        self.assertEqual(mod.check_ok_response({"ok": True}), [])
        self.assertTrue(mod.check_ok_response({"ok": 1}))
        self.assertTrue(mod.check_ok_response({}))

    def test_search_unauthenticated(self):
        self.assertEqual(mod.check_request("search"), [])

    def test_publish_requires_raw_token(self):
        self.assertTrue(mod.check_request("publish"))
        self.assertTrue(mod.check_request("publish", "Bearer abc"))
        self.assertEqual(mod.check_request("publish", "abc123"), [])
        self.assertTrue(mod.check_request("owners"))
        self.assertTrue(mod.check_request("nope", "abc"))


if __name__ == "__main__":
    unittest.main()
