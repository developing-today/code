import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from dns_ddr_policy import evaluate_ddr

REC = {"priority": 1, "target": "dns.example.net", "alpn": ["h2"],
       "ipv4hint": ["192.0.2.53"], "adn_validated": False}


class DdrPolicyTest(unittest.TestCase):
    def test_same_operator_upgrade(self):
        self.assertEqual(evaluate_ddr("192.0.2.53", [REC])["decision"],
                         "upgrade")

    def test_foreign_hints_no_adn_stays_cleartext(self):
        rec = dict(REC, ipv4hint=["198.51.100.9"])
        self.assertEqual(evaluate_ddr("192.0.2.53", [rec])["decision"],
                         "stay_cleartext")

    def test_adn_validated_upgrade(self):
        rec = dict(REC, ipv4hint=["198.51.100.9"], adn_validated=True)
        self.assertEqual(evaluate_ddr("192.0.2.53", [rec])["decision"],
                         "upgrade")

    def test_strict_refuses_fallback(self):
        self.assertEqual(
            evaluate_ddr("192.0.2.53", [], mode="strict")["decision"],
            "reject")

    def test_alias_mode_not_usable(self):
        rec = dict(REC, priority=0)
        self.assertEqual(evaluate_ddr("192.0.2.53", [rec])["decision"],
                         "stay_cleartext")

    def test_cleartext_alpn_rejected(self):
        rec = dict(REC, alpn=["dns"])
        self.assertEqual(evaluate_ddr("192.0.2.53", [rec])["decision"],
                         "stay_cleartext")

    def test_loop_target_rejected(self):
        rec = dict(REC, target="resolver.arpa")
        self.assertEqual(evaluate_ddr("192.0.2.53", [rec])["decision"],
                         "stay_cleartext")

    def test_unknown_mode_rejected(self):
        self.assertEqual(
            evaluate_ddr("192.0.2.53", [REC], mode="yolo")["decision"],
            "reject")


if __name__ == "__main__":
    unittest.main()
