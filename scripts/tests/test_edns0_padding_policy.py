"""EDNS(0) padding policy tests (#27288)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "edns0_padding_policy.py"
spec = importlib.util.spec_from_file_location("edns0_padding_policy", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class Edns0PaddingTest(unittest.TestCase):
    def test_query_block_128(self):
        self.assertEqual(mod.padded_length(1, "dot", "query"), 128)
        self.assertEqual(mod.padded_length(128, "doh", "query"), 128)
        self.assertEqual(mod.padded_length(129, "doq", "query"), 256)

    def test_response_block_468(self):
        self.assertEqual(mod.padded_length(1, "dot", "response"), 468)
        self.assertEqual(mod.padded_length(469, "doh", "response"), 936)

    def test_cleartext_omits_padding(self):
        self.assertEqual(mod.padded_length(37, "udp", "query"), 37)
        self.assertEqual(mod.padded_length(37, "tcp", "response"), 37)
        self.assertEqual(mod.padding_octets(37, "udp", "query"), 0)

    def test_option_round_trip(self):
        data = mod.encode_padding_option(64)
        self.assertEqual(mod.decode_padding_option(data), 64)

    def test_nonzero_padding_rejected(self):
        data = bytearray(mod.encode_padding_option(4))
        data[-1] = 1
        with self.assertRaises(ValueError):
            mod.decode_padding_option(bytes(data))

    def test_wrong_option_code_rejected(self):
        import struct

        with self.assertRaises(ValueError):
            mod.decode_padding_option(struct.pack("!HH", 8, 0))

    def test_good_encrypted_config_passes(self):
        cfg = {"transport": "dot", "emits_padding": True, "tls_compression": False}
        self.assertEqual(mod.check_client_config(cfg), [])

    def test_bad_configs_flagged(self):
        cfg = {"transport": "doh", "emits_padding": False, "tls_compression": True}
        text = " ".join(mod.check_client_config(cfg))
        self.assertIn("not emitted", text)
        self.assertIn("compression", text)
        clear = {"transport": "udp", "emits_padding": True}
        self.assertIn("cleartext", " ".join(mod.check_client_config(clear)))


if __name__ == "__main__":
    unittest.main()
