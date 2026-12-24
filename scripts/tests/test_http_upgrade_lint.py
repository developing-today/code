import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from http_upgrade_lint import audit_hop, audit_response


class HttpUpgradeTests(unittest.TestCase):
    def test_good_101(self):
        h = {"Upgrade": "websocket", "Connection": "Upgrade"}
        self.assertEqual(audit_response(101, h), [])

    def test_101_without_connection_pairing(self):
        findings = audit_response(101, {"Upgrade": "websocket"})
        self.assertTrue(any("Connection: Upgrade" in f for f in findings))

    def test_101_without_upgrade_header(self):
        findings = audit_response(101, {"Connection": "Upgrade"})
        self.assertTrue(any("without an Upgrade" in f for f in findings))

    def test_426_needs_upgrade_list(self):
        self.assertTrue(audit_response(426, {}))
        self.assertEqual(
            audit_response(426, {"Upgrade": "TLS/1.2",
                                 "Connection": "Upgrade"}), [])

    def test_stray_upgrade_on_200(self):
        self.assertTrue(audit_response(200, {"Upgrade": "websocket"}))

    def test_h2c_upgrade_obsolete(self):
        h = {"Upgrade": "h2c", "Connection": "Upgrade, HTTP2-Settings"}
        self.assertTrue(any("h2c" in f for f in audit_response(101, h)))

    def test_raw_upgrade_onto_h2_flagged(self):
        h = {"Upgrade": "websocket", "Connection": "Upgrade"}
        findings = audit_hop("http/2", h)
        self.assertTrue(any("Extended CONNECT" in f for f in findings))
        self.assertTrue(any("hop-by-hop" in f for f in findings))

    def test_h1_hop_and_extended_connect_clean(self):
        h = {"Upgrade": "websocket", "Connection": "Upgrade"}
        self.assertEqual(audit_hop("http/1.1", h), [])
        self.assertEqual(
            audit_hop("h3", {":protocol": "websocket"},
                      extended_connect=True), [])


if __name__ == "__main__":
    unittest.main()
