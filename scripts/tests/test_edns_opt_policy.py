import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from edns_opt_policy import (build_opt, cache_opt, forward_opt,
                             next_transport, options_by_code,
                             parse_opt_rdata)


def opt(code, data):
    return struct.pack("!HH", code, len(data)) + data


class EdnsOptPolicyTests(unittest.TestCase):
    def test_parse_order_independent(self):
        a = parse_opt_rdata(opt(8, b"abcd") + opt(12, b"\0" * 4))
        b = parse_opt_rdata(opt(12, b"\0" * 4) + opt(8, b"abcd"))
        self.assertEqual(options_by_code(a), options_by_code(b))

    def test_duplicate_codes_preserved(self):
        opts = parse_opt_rdata(opt(65001, b"a") + opt(65001, b"b"))
        self.assertEqual(options_by_code(opts)[65001], [b"a", b"b"])

    def test_truncated_header_rejected(self):
        with self.assertRaises(ValueError):
            parse_opt_rdata(b"\x00\x08\x00")

    def test_truncated_data_rejected(self):
        with self.assertRaises(ValueError):
            parse_opt_rdata(struct.pack("!HH", 8, 9) + b"ab")

    def test_empty_rdata(self):
        self.assertEqual(parse_opt_rdata(b""), ())

    def test_udp_cap_applied(self):
        self.assertEqual(build_opt(4096).udp_payload_size, 1232)
        self.assertEqual(build_opt(512).udp_payload_size, 512)

    def test_below_floor_refused(self):
        with self.assertRaises(ValueError):
            build_opt(511)

    def test_opt_never_forwarded_or_cached(self):
        rec = build_opt(1232)
        self.assertIsNone(forward_opt(rec))
        self.assertIsNone(cache_opt(rec))

    def test_truncation_means_tcp(self):
        self.assertEqual(next_transport(truncated=True, advertised_udp=4096),
                         "tcp")
        self.assertEqual(next_transport(truncated=False, advertised_udp=1232),
                         "udp")


if __name__ == "__main__":
    unittest.main()
