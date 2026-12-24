"""Tests for dot_rfc7858_guard (lane GL)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "dot_rfc7858_guard.py"
spec = importlib.util.spec_from_file_location("dot_rfc7858_guard", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


import base64


def pin(b, role, exp):
    return mod.SpkiPin(base64.b64encode(bytes([b]) * 32).decode(), role, exp)


def ep(**kw):
    d = dict(
        host="dns.example.com",
        port=853,
        pins=(pin(1, "primary", 2000), pin(2, "backup", 3000)),
        tls_version=(1, 3),
    )
    d.update(kw)
    return mod.DotEndpoint(**d)


class DotRfc7858GuardTest(unittest.TestCase):
    def test_valid_endpoint(self):
        mod.validate_endpoint(ep(), now=1000)

    def test_port_must_be_853(self):
        with self.assertRaises(mod.DotError):
            mod.validate_endpoint(ep(port=53), now=1000)
        with self.assertRaises(mod.DotError):
            mod.validate_endpoint(ep(port=443), now=1000)

    def test_plaintext_fallback_refused(self):
        with self.assertRaises(mod.DotError):
            mod.validate_endpoint(ep(plaintext_fallback=True), now=1000)

    def test_backup_pin_required(self):
        with self.assertRaises(mod.DotError):
            mod.validate_endpoint(ep(pins=(pin(1, "primary", 2000),)), now=1000)
        with self.assertRaises(mod.DotError):
            mod.validate_endpoint(
                ep(pins=(pin(1, "primary", 2000), pin(2, "primary", 3000))), now=1000
            )

    def test_duplicate_pins_refused(self):
        with self.assertRaises(mod.DotError):
            mod.validate_endpoint(
                ep(pins=(pin(1, "primary", 2000), pin(1, "backup", 3000))), now=1000
            )

    def test_expired_pins_refused(self):
        with self.assertRaises(mod.DotError):
            mod.validate_endpoint(ep(), now=2500)

    def test_presented_pin_match_and_mismatch(self):
        presented = base64.b64encode(bytes([2]) * 32).decode()
        self.assertEqual(
            mod.check_presented_pin(ep(), presented, now=1000).role, "backup"
        )
        other = base64.b64encode(bytes([9]) * 32).decode()
        with self.assertRaises(mod.DotError):
            mod.check_presented_pin(ep(), other, now=1000)

    def test_tls_floor_and_pin_shape(self):
        with self.assertRaises(mod.DotError):
            mod.validate_endpoint(ep(tls_version=(1, 1)), now=1000)
        with self.assertRaises(mod.DotError):
            mod.SpkiPin("aGVsbG8=", "primary", 2000)


if __name__ == "__main__":
    unittest.main()
