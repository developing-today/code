import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from cluster_firmware_baseline_gate import (  # noqa: E402
    example_matrix_and_baseline, validate_firmware_baseline)


class ClusterFirmwareBaselineGateTest(unittest.TestCase):
    def setUp(self):
        self.matrix, self.baseline = example_matrix_and_baseline()

    def test_complete_source_backed_baseline_validates(self):
        self.assertEqual(
            validate_firmware_baseline(self.matrix, self.baseline),
            (True, []))

    def test_incomplete_matrix_refuses_baseline(self):
        self.matrix["complete"] = False
        ok, findings = validate_firmware_baseline(
            self.matrix, self.baseline)
        self.assertFalse(ok)
        self.assertTrue(any("incomplete" in f for f in findings))

    def test_missing_matrix_setting_refused(self):
        del self.matrix["machines"][0]["settings"]["boot_order"]
        ok, findings = validate_firmware_baseline(
            self.matrix, self.baseline)
        self.assertFalse(ok)
        self.assertTrue(any("boot_order is missing" in f for f in findings))

    def test_invented_target_version_refused(self):
        self.baseline["target_versions"][0]["bios_version"] = "9.9"
        ok, findings = validate_firmware_baseline(
            self.matrix, self.baseline)
        self.assertFalse(ok)
        self.assertTrue(any("invented value" in f for f in findings))

    def test_uncovered_setting_refused(self):
        del self.baseline["settings"]["remote_access"]
        ok, findings = validate_firmware_baseline(
            self.matrix, self.baseline)
        self.assertFalse(ok)
        self.assertTrue(any("remote_access" in f for f in findings))

    def test_dell_divergence_needs_named_exception(self):
        del self.baseline["settings"]["fan_policy"]["exceptions"]
        ok, findings = validate_firmware_baseline(
            self.matrix, self.baseline)
        self.assertFalse(ok)
        self.assertTrue(any("named exception" in f for f in findings))

    def test_exception_needs_value_and_reason(self):
        self.baseline["settings"]["fan_policy"]["exceptions"]["Dell"] = {
            "value": "dell-thermal-profile"}
        ok, findings = validate_firmware_baseline(
            self.matrix, self.baseline)
        self.assertFalse(ok)
        self.assertTrue(any("value and a reason" in f for f in findings))


if __name__ == "__main__":
    unittest.main()
