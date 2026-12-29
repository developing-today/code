"""RFC 8935 SET push-delivery tests (#27285)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc8935_set_delivery.py"
spec = importlib.util.spec_from_file_location("rfc8935_set_delivery", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)

CLAIMS = {"iss": "https://idp.example", "jti": "abc-1"}


class SetDeliveryTest(unittest.TestCase):
    def test_valid_set_empty_202(self):
        receiver = mod.SetReceiver()
        status, body, dup = receiver.receive("application/secevent+jwt", CLAIMS)
        self.assertEqual((status, body, dup), (202, b"", False))

    def test_retry_idempotent(self):
        receiver = mod.SetReceiver()
        receiver.receive("application/secevent+jwt", CLAIMS)
        status, body, dup = receiver.receive("application/secevent+jwt", CLAIMS)
        self.assertEqual((status, body, dup), (202, b"", True))
        self.assertEqual(len(receiver.accepted), 1)

    def test_other_content_type_rejected(self):
        receiver = mod.SetReceiver()
        status, _, _ = receiver.receive("application/json", CLAIMS)
        self.assertEqual(status, 400)
        status, _, _ = receiver.receive(None, CLAIMS)
        self.assertEqual(status, 400)

    def test_missing_iss_or_jti_rejected(self):
        receiver = mod.SetReceiver()
        self.assertEqual(receiver.receive(mod.SET_CONTENT_TYPE, {"jti": "x"})[0], 400)
        self.assertEqual(receiver.receive(mod.SET_CONTENT_TYPE, {"iss": "x"})[0], 400)

    def test_same_jti_other_issuer_accepted(self):
        receiver = mod.SetReceiver()
        receiver.receive(mod.SET_CONTENT_TYPE, CLAIMS)
        status, _, dup = receiver.receive(
            mod.SET_CONTENT_TYPE, {"iss": "https://other.example", "jti": "abc-1"}
        )
        self.assertEqual((status, dup), (202, False))

    def test_tls_dns_id(self):
        self.assertEqual(mod.validate_tls_peer("rx.example", ["rx.example"]), [])
        self.assertTrue(mod.validate_tls_peer("rx.example", ["evil.example"]))

    def test_tls_dane_required(self):
        findings = mod.validate_tls_peer(
            "rx.example", ["rx.example"], dane_tlsa=[], dane_required=True
        )
        self.assertTrue(any("DANE" in f for f in findings))

    def test_receiver_config(self):
        good = {
            "content_type": mod.SET_CONTENT_TYPE,
            "success_status": 202,
            "success_body": "",
            "dedupe_iss_jti": True,
            "tls_dns_id_validation": True,
        }
        self.assertEqual(mod.check_receiver_config(good), [])
        bad = dict(good, success_status=200, dedupe_iss_jti=False)
        self.assertEqual(len(mod.check_receiver_config(bad)), 2)


if __name__ == "__main__":
    unittest.main()
