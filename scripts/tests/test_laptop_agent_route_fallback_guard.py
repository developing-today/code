import sys, unittest

sys.path.insert(0, "scripts")
from laptop_agent_route_fallback_guard import validate, GOOD


class T(unittest.TestCase):
    def test_binary_route_preferred(self):
        r = dict(GOOD)
        r["route"] = "python"
        self.assertIn("binary_route_preferred", validate(r))

    def test_skew_named(self):
        r = dict(GOOD)
        r["version_skew_named"] = False
        self.assertIn("skew_named", validate(r))

    def test_fallback_declared(self):
        r = dict(GOOD)
        r["fallback_declared"] = False
        self.assertIn("fallback_declared", validate(r))

    def test_no_silent_python(self):
        r = dict(GOOD)
        r["silent_python_fallback"] = True
        self.assertIn("no_silent_python", validate(r))

    def test_health_probed(self):
        r = dict(GOOD)
        r["health_probed"] = False
        self.assertIn("health_probed", validate(r))

    def test_timeout_bounded(self):
        r = dict(GOOD)
        r["timeout_seconds"] = 999
        self.assertIn("timeout_bounded", validate(r))

    def test_error_named(self):
        r = dict(GOOD)
        r["error_kind"] = "unknown"
        self.assertIn("error_named", validate(r))

    def test_retry_bounded(self):
        r = dict(GOOD)
        r["retries"] = 9
        self.assertIn("retry_bounded", validate(r))


if __name__ == "__main__":
    unittest.main()
