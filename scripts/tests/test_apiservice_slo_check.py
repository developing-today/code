import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from apiservice_slo_check import check_apiservice, check_fleet, slo_holds


def good(**over):
    rec = {
        "name": "v1alpha1.example.com", "group": "example.com",
        "version": "v1alpha1", "available": True,
        "discovery_latency_seconds": 0.4, "ca_bundle": "LS0t",
        "insecure_skip_tls_verify": False,
        "service_namespace": "kube-system", "service_name": "api",
    }
    rec.update(over)
    return rec


class ApiServiceSloTests(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(check_apiservice(good()), [])

    def test_latency_at_budget_passes(self):
        self.assertEqual(
            check_apiservice(good(discovery_latency_seconds=5.0)), [])

    def test_latency_over_budget_flagged(self):
        self.assertIn("latency-over-budget",
                      check_apiservice(good(discovery_latency_seconds=5.1)))

    def test_unmeasured_latency_flagged(self):
        self.assertIn("latency-unmeasured",
                      check_apiservice(good(discovery_latency_seconds=None)))

    def test_unavailable_flagged(self):
        self.assertIn("not-available",
                      check_apiservice(good(available=False)))

    def test_insecure_skip_flagged_not_double_counted(self):
        codes = check_apiservice(good(insecure_skip_tls_verify=True,
                                      ca_bundle=None))
        self.assertIn("insecure-skip-tls-verify", codes)
        self.assertNotIn("missing-ca-bundle", codes)

    def test_missing_ca_bundle_flagged(self):
        self.assertIn("missing-ca-bundle",
                      check_apiservice(good(ca_bundle="")))

    def test_fleet_aggregation(self):
        fleet = [good(), good(name="bad.example.com", available=False)]
        self.assertFalse(slo_holds(fleet))
        self.assertEqual(list(check_fleet(fleet)), ["bad.example.com"])
        self.assertTrue(slo_holds([good()]))


if __name__ == "__main__":
    unittest.main()
