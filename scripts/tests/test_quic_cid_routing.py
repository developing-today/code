import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from quic_cid_routing import (
    RoutingTable,
    evaluate_0rtt,
    mint_cid,
    parse_cid,
    stateless_reset_token,
    verify_reset_token,
)


def early(**kw):
    base = dict(
        method="GET",
        ticket_age_seconds=10.0,
        max_ticket_age_seconds=604800.0,
        early_data_bytes=512,
        max_early_data_bytes=16384,
        nonce="n1",
        seen_nonces=set(),
    )
    base.update(kw)
    return evaluate_0rtt(**base)


class T(unittest.TestCase):
    def test_mint_route_roundtrip(self):
        table = RoutingTable({7: "backend-7", 9: "backend-9"})
        self.assertEqual(table.route(mint_cid(9, 123)), "backend-9")
        self.assertEqual(parse_cid(mint_cid(7, 0)), 7)

    def test_unknown_backend_unroutable(self):
        self.assertIsNone(RoutingTable({7: "b7"}).route(mint_cid(8, 1)))

    def test_corrupt_cid_unroutable(self):
        cid = bytearray(mint_cid(7, 1))
        cid[3] ^= 0xFF
        self.assertIsNone(parse_cid(bytes(cid)))
        self.assertIsNone(parse_cid(b"\x01\x02"))

    def test_mint_bounds(self):
        with self.assertRaises(ValueError):
            mint_cid(0x10000, 0)
        with self.assertRaises(ValueError):
            mint_cid(1, -1)

    def test_stateless_reset_token(self):
        cid = mint_cid(7, 5)
        token = stateless_reset_token(b"cluster-key", cid)
        self.assertEqual(len(token), 16)
        self.assertTrue(verify_reset_token(b"cluster-key", cid, token))
        self.assertFalse(verify_reset_token(b"other-key", cid, token))
        self.assertFalse(verify_reset_token(b"cluster-key", cid, b"\x00" * 16))

    def test_0rtt_accepts_idempotent_fresh(self):
        self.assertEqual(early(), (True, "accepted"))
        self.assertEqual(early(method="PUT")[0], True)

    def test_0rtt_rejections_name_clause(self):
        self.assertEqual(early(method="POST"), (False, "non-idempotent-method"))
        self.assertEqual(
            early(ticket_age_seconds=999999.0), (False, "ticket-too-old")
        )
        self.assertEqual(
            early(early_data_bytes=99999), (False, "early-data-over-cap")
        )
        self.assertEqual(
            early(seen_nonces={"n1"}), (False, "replay-nonce-seen")
        )


if __name__ == "__main__":
    unittest.main()
