import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cert_dns_plan_guard import (
    DnsPlanError, apply_decision, caa_record, deny_all_caa,
    plan_digest, tlsa_record, verify_plan)

RECORDS = [caa_record("svc.example.com", "fleet-ca"),
           tlsa_record("svc.example.com", 443, "a" * 64)]

class T(unittest.TestCase):
    def test_caa_shape(self):
        r = caa_record("svc.example.com", "fleet-ca", critical=True)
        self.assertEqual(r["flags"], 128)
        with self.assertRaises(DnsPlanError):
            caa_record("not a host", "fleet-ca")
        with self.assertRaises(DnsPlanError):
            caa_record("svc.example.com", 'bad"; evil')
    def test_deny_all_distinct(self):
        self.assertEqual(deny_all_caa("x.example.com")["value"], ";")
    def test_tlsa_name_and_digest(self):
        r = tlsa_record("svc.example.com", 443, "b" * 64)
        self.assertEqual(r["name"], "_443._tcp.svc.example.com")
        with self.assertRaises(DnsPlanError):
            tlsa_record("svc.example.com", 443, "xyz")
        with self.assertRaises(DnsPlanError):
            tlsa_record("svc.example.com", 0, "b" * 64)
    def test_digest_order_independent(self):
        self.assertEqual(plan_digest(RECORDS),
                         plan_digest(list(reversed(RECORDS))))
    def test_verify_flags_tlsa_without_caa(self):
        only_tlsa = [tlsa_record("svc.example.com", 443, "a" * 64)]
        v = verify_plan(only_tlsa, plan_digest(only_tlsa))
        self.assertEqual(v["tlsa_without_caa"], ["svc.example.com"])
        self.assertTrue(verify_plan(RECORDS,
                                    plan_digest(RECORDS))["matches"])
    def test_apply_gated(self):
        d = plan_digest(RECORDS)
        self.assertFalse(apply_decision(RECORDS, d, False)["apply"])
        self.assertTrue(apply_decision(RECORDS, d, True)["apply"])
    def test_apply_drift_refused(self):
        d = plan_digest(RECORDS)
        drifted = RECORDS + [deny_all_caa("other.example.com")]
        v = apply_decision(drifted, d, True)
        self.assertFalse(v["apply"])
        self.assertIn("drifted", v["reason"])

if __name__ == "__main__":
    unittest.main()
