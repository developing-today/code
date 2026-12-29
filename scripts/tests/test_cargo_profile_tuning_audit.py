import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from cargo_profile_tuning_audit import (  # noqa: E402
    audit_profiles,
    check_split_debuginfo,
    evaluate_benchmark,
    release_profiles_untouched,
)


class TestAuditProfiles(unittest.TestCase):
    def test_selective_override_inventoried(self):
        a = audit_profiles("[profile.dev.package.serde]\nopt-level = 2\n")
        self.assertEqual(a["selective_overrides"], {"serde": 2})
        self.assertEqual(a["findings"], [])

    def test_wildcard_flagged_not_selective(self):
        a = audit_profiles('[profile.dev.package."*"]\nopt-level = 2\n')
        self.assertEqual(a["selective_overrides"], {})
        self.assertTrue(any("wildcard" in f for f in a["findings"]))

    def test_invalid_opt_level_and_split(self):
        a = audit_profiles(
            "[profile.dev.package.x]\nopt-level = 9\n"
            '[profile.dev]\nsplit-debuginfo = "sideways"\n'
        )
        self.assertEqual(len(a["findings"]), 2, a)

    def test_split_platform_scoping(self):
        self.assertTrue(check_split_debuginfo("linux", "unpacked"))
        self.assertEqual(check_split_debuginfo("macos", "unpacked"), [])
        self.assertEqual(check_split_debuginfo("windows", "packed"), [])
        self.assertTrue(check_split_debuginfo("plan9", "packed"))

    def test_release_profiles_untouched(self):
        before = "[profile.release]\nlto = true\n[profile.dev]\ndebug = true\n"
        after = "[profile.release]\nlto = true\n[profile.dev]\ndebug = false\n"
        self.assertEqual(release_profiles_untouched(before, after), [])
        changed = "[profile.release]\nlto = false\n"
        self.assertTrue(release_profiles_untouched(before, changed))


class TestBenchmark(unittest.TestCase):
    def test_adopt_on_real_gain(self):
        v = evaluate_benchmark(
            {"test_runtime_s": 100.0, "link_time_s": 20.0},
            {"test_runtime_s": 88.0, "link_time_s": 20.3},
        )
        self.assertTrue(v["adopt"], v)
        self.assertEqual(v["deltas_pct"]["test_runtime_s"], -12.0)

    def test_negative_result_recorded(self):
        v = evaluate_benchmark(
            {"test_runtime_s": 100.0, "link_time_s": 20.0},
            {"test_runtime_s": 99.0, "link_time_s": 19.8},
        )
        self.assertFalse(v["adopt"])
        self.assertIn("negative result", v["reason"])

    def test_regression_blocks_adoption(self):
        v = evaluate_benchmark(
            {"test_runtime_s": 100.0, "link_time_s": 20.0},
            {"test_runtime_s": 85.0, "link_time_s": 23.0},
        )
        self.assertFalse(v["adopt"])
        self.assertIn("regressed", v["reason"])

    def test_missing_measurement_cannot_judge(self):
        v = evaluate_benchmark(
            {"test_runtime_s": 100.0}, {"test_runtime_s": 80.0, "link_time_s": 1.0}
        )
        self.assertFalse(v["adopt"])


if __name__ == "__main__":
    unittest.main()
