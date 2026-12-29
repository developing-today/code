import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from t3_proxy_provisioning_guard import *
import t3_proxy_provisioning_guard as m


class T(unittest.TestCase):
    def s(self):
        return dict(
            {
                "secret_name": "FLEET_T3_SESSION_PROXY",
                "materialize_mode": 0o600,
                "materialize_inside_job": True,
                "missing_enrollment_fails_by_name": True,
                "https_proxy_set": True,
                "cleanup_after_job": True,
                "log_masks_value": True,
            }
        )

    def test_good(self):
        self.assertEqual(m.check_plan(self.s()), [])

    def test_wrong_name(self):
        s = self.s()
        s["secret_name"] = "X"
        self.assertTrue(m.check_plan(s))

    def test_value_in_args(self):
        s = self.s()
        s["value_in_dispatch_args"] = True
        self.assertTrue(any("dispatch_args" in f for f in m.check_plan(s)))

    def test_value_in_logs(self):
        s = self.s()
        s["value_in_logs"] = True
        self.assertTrue(any("logs" in f for f in m.check_plan(s)))

    def test_mode(self):
        s = self.s()
        s["materialize_mode"] = 0o644
        self.assertTrue(any("0600" in f for f in m.check_plan(s)))

    def test_not_inside(self):
        s = self.s()
        s["materialize_inside_job"] = False
        self.assertTrue(m.check_plan(s))

    def test_missing_silent(self):
        s = self.s()
        s["missing_enrollment_fails_by_name"] = False
        self.assertTrue(any("naming" in f for f in m.check_plan(s)))

    def test_argv(self):
        s = self.s()
        s["credential_in_argv"] = True
        self.assertTrue(any("argv" in f for f in m.check_plan(s)))


if __name__ == "__main__":
    unittest.main()
