"""Tests for dns_tcp_pipelining (lane GL)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "dns_tcp_pipelining.py"
spec = importlib.util.spec_from_file_location("dns_tcp_pipelining", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class DnsTcpPipeliningTest(unittest.TestCase):
    def test_frame_round_trip(self):
        dec = mod.FrameDecoder()
        self.assertEqual(dec.feed(mod.frame(b"abc")), [b"abc"])

    def test_partial_frame_waits(self):
        dec = mod.FrameDecoder()
        wire = mod.frame(b"hello")
        self.assertEqual(dec.feed(wire[:4]), [])
        self.assertEqual(dec.feed(wire[4:]), [b"hello"])
        self.assertEqual(dec.pending_bytes, 0)

    def test_coalesced_frames_split(self):
        dec = mod.FrameDecoder()
        self.assertEqual(dec.feed(mod.frame(b"a") + mod.frame(b"bb")), [b"a", b"bb"])

    def test_empty_and_oversize_refused(self):
        with self.assertRaises(mod.DnsTcpError):
            mod.frame(b"")
        with self.assertRaises(mod.DnsTcpError):
            mod.frame(b"x" * 65536)
        dec = mod.FrameDecoder()
        with self.assertRaises(mod.DnsTcpError):
            dec.feed(b"\x00\x00")

    def test_out_of_order_matching(self):
        p = mod.Pipeline()
        p.register(mod.Query(1, "a.example", 1))
        p.register(mod.Query(2, "b.example", 28))
        self.assertEqual(p.match_response(2, "B.example.", 28).qname, "b.example")
        self.assertEqual(p.in_flight, 1)

    def test_question_mismatch_refused_and_kept(self):
        p = mod.Pipeline()
        p.register(mod.Query(7, "a.example", 1))
        with self.assertRaises(mod.DnsTcpError):
            p.match_response(7, "evil.example", 1)
        with self.assertRaises(mod.DnsTcpError):
            p.match_response(7, "a.example", 28)
        self.assertEqual(p.match_response(7, "a.example", 1).message_id, 7)

    def test_duplicate_id_and_unknown_refused(self):
        p = mod.Pipeline()
        p.register(mod.Query(3, "a.example", 1))
        with self.assertRaises(mod.DnsTcpError):
            p.register(mod.Query(3, "b.example", 1))
        with self.assertRaises(mod.DnsTcpError):
            p.match_response(9, "a.example", 1)

    def test_idle_bound(self):
        self.assertFalse(mod.idle_expired(100.0, 105.0))
        self.assertTrue(mod.idle_expired(100.0, 111.0))
        with self.assertRaises(mod.DnsTcpError):
            mod.idle_expired(100.0, 99.0)


if __name__ == "__main__":
    unittest.main()
