import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from opamp_supervisor_profile import validate, GOOD  # noqa: E402


def codes(findings):
    return {f["code"] for f in findings}


class TestProfile(unittest.TestCase):
    def test_good_profile_conforms(self):
        self.assertEqual(validate(copy.deepcopy(GOOD)), [])

    def test_no_retained_previous(self):
        p = copy.deepcopy(GOOD)
        p["rollback"]["retain_previous"] = False
        self.assertIn("rollback-not-retained", codes(validate(p)))

    def test_unbounded_attempts(self):
        p = copy.deepcopy(GOOD)
        p["rollback"]["max_attempts"] = 99
        self.assertIn("rollback-attempts-unbounded", codes(validate(p)))

    def test_short_health_window(self):
        p = copy.deepcopy(GOOD)
        p["rollback"]["health_window_seconds"] = 5
        self.assertIn("health-window-too-short", codes(validate(p)))

    def test_non_atomic_apply(self):
        p = copy.deepcopy(GOOD)
        p["atomic_config_apply"] = False
        self.assertIn("config-apply-not-atomic", codes(validate(p)))

    def test_missing_identity_attribute(self):
        p = copy.deepcopy(GOOD)
        del p["self_telemetry"]["resource_attributes"]["service.instance.id"]
        self.assertIn("self-telemetry-identity", codes(validate(p)))

    def test_telemetry_through_managed_collector_only(self):
        p = copy.deepcopy(GOOD)
        p["self_telemetry"]["via_managed_collector_only"] = True
        self.assertIn("self-telemetry-blinded-by-collector",
                      codes(validate(p)))

    def test_report_interval_bounds(self):
        p = copy.deepcopy(GOOD)
        p["self_telemetry"]["report_interval_seconds"] = 3600
        self.assertIn("report-interval-out-of-bounds", codes(validate(p)))


if __name__ == "__main__":
    unittest.main()
