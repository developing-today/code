import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import k8s_hpa_antithrash_lint as lint  # noqa: E402


def codes(findings):
    return {f.code for f in findings}


def good_hpa():
    return {
        "apiVersion": "autoscaling/v2",
        "kind": "HorizontalPodAutoscaler",
        "spec": {
            "scaleTargetRef": {
                "apiVersion": "apps/v1",
                "kind": "Deployment",
                "name": "cache",
            },
            "minReplicas": 2,
            "maxReplicas": 20,
            "metrics": [
                {
                    "type": "Resource",
                    "resource": {
                        "name": "cpu",
                        "target": {"type": "Utilization", "averageUtilization": 70},
                    },
                }
            ],
            "behavior": {
                "scaleUp": {"stabilizationWindowSeconds": 0},
                "scaleDown": {
                    "stabilizationWindowSeconds": 600,
                    "policies": [
                        {"type": "Percent", "value": 25, "periodSeconds": 300}
                    ],
                },
            },
        },
    }


class HpaAntithrashLintTest(unittest.TestCase):
    def test_good_hpa_passes(self):
        self.assertEqual(lint.validate(good_hpa()), [])

    def test_short_scale_down_window_rejected(self):
        bad = good_hpa()
        bad["spec"]["behavior"]["scaleDown"]["stabilizationWindowSeconds"] = 60
        self.assertIn("scale-down-window-too-short", codes(lint.validate(bad)))

    def test_inverted_asymmetry_rejected(self):
        bad = good_hpa()
        bad["spec"]["behavior"]["scaleUp"]["stabilizationWindowSeconds"] = 900
        self.assertIn("asymmetry-inverted", codes(lint.validate(bad)))

    def test_uncapped_scale_down_rejected(self):
        bad = good_hpa()
        del bad["spec"]["behavior"]["scaleDown"]["policies"]
        self.assertIn("scale-down-uncapped", codes(lint.validate(bad)))

    def test_percent_policy_cap_enforced(self):
        bad = good_hpa()
        bad["spec"]["behavior"]["scaleDown"]["policies"][0]["value"] = 100
        self.assertIn("policy-percent-uncapped", codes(lint.validate(bad)))

    def test_pinned_replicas_and_no_metrics_rejected(self):
        bad = good_hpa()
        bad["spec"]["minReplicas"] = 20
        bad["spec"]["metrics"] = []
        found = codes(lint.validate(bad))
        self.assertIn("pinned-replicas", found)
        self.assertIn("no-metrics", found)

    def test_implicit_window_warns_not_errors(self):
        bad = good_hpa()
        del bad["spec"]["behavior"]["scaleDown"]["stabilizationWindowSeconds"]
        findings = lint.validate(bad)
        self.assertIn("scale-down-window-implicit", codes(findings))
        self.assertEqual(lint.errors(findings), [])


if __name__ == "__main__":
    unittest.main()
