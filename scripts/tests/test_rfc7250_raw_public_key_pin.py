import base64, hashlib, sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rfc7250_raw_public_key_pin import (
    ALERT_UNSUPPORTED_CERTIFICATE, normalize_pin, spki_pin,
    validate_config, verify_peer)

DER = b"\x30\x2a\x30\x05\x06\x03\x2b\x65\x70\x03\x21\x00" + b"\x01" * 32
PIN = spki_pin(DER)
BACKUP = "11" * 32
GOOD = {"raw_public_key": True, "spki_pins": [PIN, BACKUP],
        "cert_types": ["RawPublicKey"]}


class RawPublicKeyPin(unittest.TestCase):
    def rules(self, cfg):
        return {f["rule"] for f in validate_config(cfg)}

    def test_good_config_passes(self):
        self.assertEqual(validate_config(GOOD), [])

    def test_disabled_mode_no_findings(self):
        self.assertEqual(validate_config({"raw_public_key": False}), [])

    def test_allowlist_or_dane_required(self):
        self.assertIn("pin-allowlist-required",
                      self.rules({"raw_public_key": True}))
        cfg = {"raw_public_key": True, "dane_verifier": True}
        self.assertEqual(validate_config(cfg), [])

    def test_single_pin_rotation_warning(self):
        self.assertIn("pin-rotation",
                      self.rules(dict(GOOD, spki_pins=[PIN])))

    def test_malformed_pin(self):
        self.assertIn("pin-malformed",
                      self.rules(dict(GOOD, spki_pins=["xyz", BACKUP])))

    def test_silent_fallback_and_unpinned_rejected(self):
        cfg = dict(GOOD, fallback_to_x509=True, accept_unpinned=True)
        self.assertEqual(self.rules(cfg),
                         {"fallback-not-explicit", "accept-unpinned"})

    def test_verify_accepts_pinned_peer(self):
        result = verify_peer(DER, [BACKUP, PIN])
        self.assertTrue(result["accepted"])
        self.assertEqual(result["via"], "spki-allowlist")

    def test_verify_base64_pin(self):
        b64 = base64.b64encode(hashlib.sha256(DER).digest()).decode()
        self.assertEqual(normalize_pin(b64), PIN)
        self.assertTrue(verify_peer(DER, [b64])["accepted"])

    def test_mismatch_fails_closed_with_alert(self):
        result = verify_peer(DER, [BACKUP])
        self.assertFalse(result["accepted"])
        self.assertEqual(result["alert"], ALERT_UNSUPPORTED_CERTIFICATE)

    def test_dane_verifier_path(self):
        result = verify_peer(DER, [], dane_verifier=lambda p: p == PIN)
        self.assertTrue(result["accepted"])
        self.assertEqual(result["via"], "dane")
        self.assertFalse(
            verify_peer(DER, [], dane_verifier=lambda p: False)["accepted"])


if __name__ == "__main__":
    unittest.main()
