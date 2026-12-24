import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ws_connect_policy as ws


class WsConnectPolicyTest(unittest.TestCase):
    def test_wss_allowlisted_admitted(self):
        self.assertTrue(ws.admit("example.com", 443, "wss",
                                 ["example.com"])["admit"])

    def test_subdomain_not_implied(self):
        self.assertFalse(ws.admit("api.example.com", 443, "wss",
                                  ["example.com"])["admit"])

    def test_plain_ws_needs_plain_entry(self):
        self.assertFalse(ws.admit("example.com", 80, "ws",
                                  ["example.com"])["admit"])
        self.assertTrue(ws.admit("example.com", 80, "ws",
                                 ["example.com!plain"])["admit"])

    def test_wildcard_allowlist_refused(self):
        with self.assertRaises(ValueError):
            ws.parse_allowlist(["*.example.com"])

    def test_port_pinned_entry(self):
        self.assertFalse(ws.admit("example.com", 443, "wss",
                                  ["example.com:8443"])["admit"])
        self.assertTrue(ws.admit("example.com", 8443, "wss",
                                 ["example.com:8443"])["admit"])

    def test_subprotocol_negotiation(self):
        self.assertEqual(ws.negotiate_subprotocol(["a", "b"], ["b"]), "b")
        self.assertIsNone(ws.negotiate_subprotocol(["a"], ["b"]))

    def test_frame_caps_and_idle_bounds(self):
        self.assertFalse(ws.check_frame(ws.MAX_FRAME_BYTES + 1, 0)["ok"])
        self.assertFalse(ws.check_frame(1, ws.MAX_MESSAGE_BYTES + 1)["ok"])
        self.assertEqual(ws.idle_timeout(1), 5)
        self.assertEqual(ws.idle_timeout(99999), 600)


if __name__ == "__main__":
    unittest.main()
