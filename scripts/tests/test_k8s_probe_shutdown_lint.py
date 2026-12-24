import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from k8s_probe_shutdown_lint import lint_pod_spec


class K8sProbeShutdownLint(unittest.TestCase):
    def rules(self, spec, **kw):
        return {f["rule"] for f in lint_pod_spec(spec, **kw)}

    def test_good_spec_passes(self):
        spec = {
            "terminationGracePeriodSeconds": 60,
            "containers": [
                {
                    "name": "api",
                    "bootSeconds": 90,
                    "startupProbe": {"periodSeconds": 10, "failureThreshold": 12},
                    "lifecycle": {"preStop": {"sleep": {"seconds": 15}}},
                }
            ],
        }
        self.assertEqual(lint_pod_spec(spec), [])

    def test_slow_boot_without_startup_probe(self):
        spec = {"containers": [{"name": "api", "bootSeconds": 90}]}
        self.assertIn("startup-probe-required", self.rules(spec))

    def test_large_liveness_delay_without_startup_probe(self):
        spec = {
            "containers": [
                {"name": "api", "livenessProbe": {"initialDelaySeconds": 120}}
            ]
        }
        self.assertIn("startup-probe-required", self.rules(spec))

    def test_startup_budget_below_boot(self):
        spec = {
            "containers": [
                {
                    "name": "api",
                    "bootSeconds": 90,
                    "startupProbe": {"periodSeconds": 5, "failureThreshold": 3},
                }
            ]
        }
        self.assertIn("startup-probe-budget", self.rules(spec))

    def test_prestop_without_explicit_grace(self):
        spec = {
            "containers": [
                {"name": "api", "lifecycle": {"preStop": {"sleep": {"seconds": 5}}}}
            ]
        }
        self.assertIn("grace-period-explicit", self.rules(spec))

    def test_prestop_exceeds_grace(self):
        spec = {
            "terminationGracePeriodSeconds": 30,
            "containers": [
                {
                    "name": "api",
                    "lifecycle": {
                        "preStop": {"exec": {"command": ["sh", "-c", "sleep 45"]}}
                    },
                }
            ],
        }
        self.assertIn("prestop-exceeds-grace", self.rules(spec))

    def test_prestop_headroom_warning(self):
        spec = {
            "terminationGracePeriodSeconds": 30,
            "containers": [
                {"name": "api", "lifecycle": {"preStop": {"sleep": {"seconds": 28}}}}
            ],
        }
        self.assertIn("prestop-headroom", self.rules(spec))

    def test_fast_container_no_findings(self):
        spec = {
            "terminationGracePeriodSeconds": 30,
            "containers": [{"name": "api", "bootSeconds": 2}],
        }
        self.assertEqual(lint_pod_spec(spec), [])


if __name__ == "__main__":
    unittest.main()
