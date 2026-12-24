import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from canonical_envelope import (
    Envelope,
    ReplayWindow,
    check_attenuation,
    decode_tlv,
    encode_tlv,
    reply_route_hash,
    route_matches,
    verify_envelope,
)


def _env(nonce=b"n1"):
    return Envelope(
        b"route-a", (frozenset({"read", "write"}), frozenset({"read"})), nonce
    )


class CanonicalEnvelopeTests(unittest.TestCase):
    def test_tlv_canonical_regardless_of_insertion_order(self):
        a = encode_tlv({0x20: b"x", 0x10: b"y"})
        b = encode_tlv({0x10: b"y", 0x20: b"x"})
        self.assertEqual(a, b)
        self.assertEqual(decode_tlv(a), {0x10: b"y", 0x20: b"x"})

    def test_decode_rejects_noncanonical(self):
        dup = (0x10).to_bytes(2, "big") + (1).to_bytes(4, "big") + b"a"
        with self.assertRaises(ValueError):
            decode_tlv(dup + dup)
        with self.assertRaises(ValueError):
            decode_tlv(dup[:-1])  # truncated value
        with self.assertRaises(ValueError):
            decode_tlv(b"\x00\x10\x00")  # truncated header

    def test_reply_route_bound_by_hash(self):
        env = _env()
        self.assertTrue(route_matches(env, reply_route_hash(b"route-a")))
        self.assertFalse(route_matches(env, reply_route_hash(b"route-b")))
        other = Envelope(b"route-b", env.cap_chain, env.nonce)
        self.assertNotEqual(env.signed_bytes(), other.signed_bytes())

    def test_attenuation_may_only_narrow(self):
        check_attenuation((frozenset({"a", "b"}), frozenset({"a"}), frozenset()))
        with self.assertRaises(ValueError):
            check_attenuation((frozenset({"a"}), frozenset({"a", "b"})))
        with self.assertRaises(ValueError):
            check_attenuation(())

    def test_carrier_never_enters_signed_bytes(self):
        env = _env()
        seen = []
        for carrier in ("quic", "email", "tor"):
            ok = verify_envelope(
                env,
                b"sig",
                lambda msg, sig: seen.append(msg) or True,
                carrier=carrier,
                revoked_signers=frozenset(),
                signer=b"s",
                replay=ReplayWindow(),
            )
            self.assertTrue(ok)
        self.assertEqual(len(set(seen)), 1)

    def test_replay_and_revocation_and_forgery_nonce(self):
        env = _env()
        replay = ReplayWindow()
        good = lambda msg, sig: True
        self.assertTrue(
            verify_envelope(
                env,
                b"s",
                good,
                carrier="wss",
                revoked_signers=frozenset(),
                signer=b"k",
                replay=replay,
            )
        )
        self.assertFalse(
            verify_envelope(
                env,
                b"s",
                good,
                carrier="wss",
                revoked_signers=frozenset(),
                signer=b"k",
                replay=replay,
            )
        )  # replay
        env2 = _env(b"n2")
        self.assertFalse(
            verify_envelope(
                env2,
                b"s",
                good,
                carrier="wss",
                revoked_signers=frozenset({b"k"}),
                signer=b"k",
                replay=replay,
            )
        )  # revoked at receipt
        self.assertFalse(
            verify_envelope(
                env2,
                b"s",
                lambda m, s: False,
                carrier="wss",
                revoked_signers=frozenset(),
                signer=b"k",
                replay=replay,
            )
        )  # forged: nonce not burned
        self.assertTrue(
            verify_envelope(
                env2,
                b"s",
                good,
                carrier="wss",
                revoked_signers=frozenset(),
                signer=b"k",
                replay=replay,
            )
        )

    def test_replay_window_full_refuses_rather_than_forgets(self):
        window = ReplayWindow(cap=1)
        self.assertTrue(window.admit(b"a"))
        self.assertFalse(window.admit(b"b"))
        self.assertFalse(window.admit(b"a"))


if __name__ == "__main__":
    unittest.main()
