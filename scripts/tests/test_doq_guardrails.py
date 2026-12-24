import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from doq_guardrails import (DoQError, FallbackBackoff, audit_config,
                            check_early_data, check_outbound_message,
                            check_stream_payload, dns_header,
                            early_data_allowed)


def msg(mid, opcode):
    return struct.pack(">HHHHHH", mid, opcode << 11, 1, 0, 0, 0)


class DoqTests(unittest.TestCase):
    def test_header_parse(self):
        self.assertEqual(dns_header(msg(0, 4)), (0, 4))
        with self.assertRaises(DoQError):
            dns_header(b"\x00\x01")

    def test_message_id_zero(self):
        check_outbound_message(msg(0, 0))
        with self.assertRaises(DoQError):
            check_outbound_message(msg(0x1234, 0))

    def test_stream_payload(self):
        payload = struct.pack(">H", 12) + msg(0, 0)
        self.assertEqual(check_stream_payload(payload), msg(0, 0))

    def test_stream_payload_length_mismatch(self):
        with self.assertRaises(DoQError):
            check_stream_payload(struct.pack(">H", 11) + msg(0, 0))
        with self.assertRaises(DoQError):
            check_stream_payload(b"\x00")

    def test_early_data_opcodes(self):
        self.assertTrue(early_data_allowed(msg(0, 0)))   # QUERY
        self.assertTrue(early_data_allowed(msg(0, 4)))   # NOTIFY
        self.assertFalse(early_data_allowed(msg(0, 5)))  # UPDATE
        self.assertFalse(early_data_allowed(msg(0, 2)))  # STATUS

    def test_check_early_data(self):
        check_early_data(msg(0, 0))
        with self.assertRaises(DoQError):
            check_early_data(msg(0, 5))
        with self.assertRaises(DoQError):
            check_early_data(msg(7, 0))

    def test_backoff_ladder_and_cap(self):
        b = FallbackBackoff(base=1.0, cap=8.0)
        self.assertEqual([b.record_failure("s", 0.0) for _ in range(5)],
                         [1.0, 2.0, 4.0, 8.0, 8.0])
        self.assertFalse(b.allowed("s", 7.0))
        self.assertTrue(b.allowed("s", 8.0))
        b.record_success("s")
        self.assertEqual(b.failures("s"), 0)
        self.assertTrue(b.allowed("s", 0.0))

    def test_audit_config(self):
        self.assertEqual(audit_config({"fallback": "dot"}), [])
        findings = audit_config({"port": 53, "alpn": ["h2"],
                                 "message_id": "random",
                                 "early_data_opcodes": [0, 5]})
        self.assertEqual(len(findings), 5)


if __name__ == "__main__":
    unittest.main()
