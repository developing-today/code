import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from quic_tls13_conformance import (  # noqa: E402
    check_client_initial, check_connection_close, check_level_transition,
    decode_connection_close, encode_tls_alert)


class TestLevelTransition(unittest.TestCase):
    def test_leftover_crypto_is_protocol_violation(self):
        f = check_level_transition("initial", "handshake", 12)
        self.assertTrue(any("PROTOCOL_VIOLATION" in x for x in f), f)

    def test_clean_upgrade(self):
        self.assertEqual(check_level_transition("handshake", "application", 0), [])

    def test_downgrade_and_unknown_level(self):
        self.assertTrue(check_level_transition("handshake", "initial", 0))
        self.assertTrue(check_level_transition("initial", "sideways", 0))


class TestClientInitial(unittest.TestCase):
    def test_padding_required(self):
        self.assertTrue(check_client_initial(1199))
        self.assertEqual(check_client_initial(1200), [])
        self.assertEqual(check_client_initial(1500), [])

    def test_server_or_non_initial_exempt(self):
        self.assertEqual(check_client_initial(200, is_client=False), [])
        self.assertEqual(check_client_initial(200, contains_initial=False), [])


class TestConnectionClose(unittest.TestCase):
    def test_alert_encoding_roundtrip(self):
        self.assertEqual(encode_tls_alert(40), 0x0128)
        self.assertEqual(decode_connection_close(0x0128),
                         {"kind": "tls_alert", "alert_description": 40})
        self.assertEqual(decode_connection_close(0x01FF)["alert_description"], 255)

    def test_alert_out_of_range(self):
        with self.assertRaises(ValueError):
            encode_tls_alert(256)

    def test_claimed_alert_mismatch_flagged(self):
        self.assertTrue(check_connection_close(0x010A, claimed_alert=40))
        self.assertEqual(check_connection_close(0x0128, claimed_alert=40), [])

    def test_transport_and_unknown_codes(self):
        self.assertEqual(decode_connection_close(0x0A)["name"],
                         "PROTOCOL_VIOLATION")
        self.assertTrue(check_connection_close(0x0200))


if __name__ == "__main__":
    unittest.main()
