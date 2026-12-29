"""Tests for set_rfc8417_guard (lane GL)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "set_rfc8417_guard.py"
spec = importlib.util.spec_from_file_location("set_rfc8417_guard", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


ISS = "https://idp.example.com"
AUD = "https://rp.example.com"
EV = "https://schemas.openid.net/secevent/risc/event-type/account-disabled"


def good():
    return (
        {"typ": "secevent+jwt", "alg": "RS256"},
        {
            "iss": ISS,
            "aud": AUD,
            "iat": 1000,
            "jti": "j1",
            "sub": "u1",
            "events": {EV: {"reason": "fraud"}},
        },
    )


def check(h, p):
    return mod.validate_set(h, p, expected_issuer=ISS, expected_audience=AUD, now=1100)


class SetRfc8417GuardTest(unittest.TestCase):
    def test_valid_set(self):
        v = check(*good())
        self.assertEqual(v.event_types, (EV,))

    def test_plain_jwt_typ_refused(self):
        h, p = good()
        h["typ"] = "JWT"
        with self.assertRaises(mod.SetError):
            check(h, p)

    def test_missing_typ_and_none_alg_refused(self):
        h, p = good()
        del h["typ"]
        with self.assertRaises(mod.SetError):
            check(h, p)
        h, p = good()
        h["alg"] = "none"
        with self.assertRaises(mod.SetError):
            check(h, p)

    def test_events_required(self):
        h, p = good()
        del p["events"]
        with self.assertRaises(mod.SetError):
            check(h, p)
        h, p = good()
        p["events"] = {}
        with self.assertRaises(mod.SetError):
            check(h, p)

    def test_issuer_audience_pinned(self):
        h, p = good()
        p["iss"] = "https://evil.example.com"
        with self.assertRaises(mod.SetError):
            check(h, p)
        h, p = good()
        p["aud"] = ["https://other.example.com"]
        with self.assertRaises(mod.SetError):
            check(h, p)

    def test_aud_list_accepted(self):
        h, p = good()
        p["aud"] = ["https://other.example.com", AUD]
        self.assertIn(AUD, check(h, p).audience)

    def test_iat_exp_jti(self):
        h, p = good()
        p["iat"] = 99999
        with self.assertRaises(mod.SetError):
            check(h, p)
        h, p = good()
        p["exp"] = 500
        with self.assertRaises(mod.SetError):
            check(h, p)
        h, p = good()
        del p["jti"]
        with self.assertRaises(mod.SetError):
            check(h, p)

    def test_subject_required_sub_id_ok(self):
        h, p = good()
        del p["sub"]
        with self.assertRaises(mod.SetError):
            check(h, p)
        p["sub_id"] = {"format": "email", "email": "a@example.com"}
        self.assertEqual(check(h, p).jwt_id, "j1")


if __name__ == "__main__":
    unittest.main()
