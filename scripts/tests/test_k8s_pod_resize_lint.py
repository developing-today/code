import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from k8s_pod_resize_lint import evaluate


def codes(w):
    return {f["code"] for f in evaluate(w)}


def cont(**kw):
    base = {
        "name": "app",
        "resources": {
            "requests": {"cpu": "500m", "memory": "256Mi"},
            "limits": {"cpu": "1", "memory": "512Mi"},
        },
        "resizePolicy": [{"resourceName": "cpu", "restartPolicy": "NotRequired"}],
    }
    base.update(kw)
    return base


class T(unittest.TestCase):
    def test_clean(self):
        w = {
            "containers": [cont()],
            "rbac": [
                {
                    "verbs": ["update"],
                    "resources": ["pods/resize"],
                    "resourceNames": ["app-0"],
                }
            ],
        }
        self.assertEqual(evaluate(w), [])

    def test_unknown_resource(self):
        w = {
            "containers": [
                cont(
                    resizePolicy=[
                        {"resourceName": "gpu", "restartPolicy": "NotRequired"}
                    ]
                )
            ]
        }
        self.assertEqual(codes(w), {"resize-unknown-resource"})

    def test_bad_restart_policy_and_duplicate(self):
        w = {
            "containers": [
                cont(
                    resizePolicy=[
                        {"resourceName": "cpu", "restartPolicy": "Sometimes"},
                        {"resourceName": "cpu", "restartPolicy": "RestartContainer"},
                    ]
                )
            ]
        }
        self.assertEqual(
            codes(w), {"resize-bad-restart-policy", "resize-duplicate-resource"}
        )

    def test_resize_without_resources(self):
        w = {"containers": [cont(resources={})]}
        self.assertEqual(codes(w), {"resize-without-resources"})

    def test_qos_change_needs_ack(self):
        c = cont(resources={"requests": {"cpu": "1"}, "limits": {"cpu": "1"}})
        self.assertEqual(codes({"containers": [c]}), {"resize-qos-change-unacked"})
        c["resizeQosAck"] = True
        self.assertEqual(evaluate({"containers": [c]}), [])

    def test_rbac_overbroad(self):
        w = {"rbac": [{"verbs": ["*"], "resources": ["*"]}]}
        self.assertEqual(
            codes(w),
            {
                "resize-rbac-overbroad-verbs",
                "resize-rbac-wildcard-resource",
                "resize-rbac-unscoped",
            },
        )

    def test_rbac_namespace_scoped_ok(self):
        w = {
            "rbac": [
                {
                    "verbs": ["patch", "get"],
                    "resources": ["pods/resize"],
                    "namespaceScoped": True,
                }
            ]
        }
        self.assertEqual(evaluate(w), [])

    def test_pending_and_stuck_conditions(self):
        w = {
            "conditions": [
                {"type": "PodResizePending", "status": "True", "reason": "Infeasible"},
                {"type": "PodResizeInProgress", "status": "True", "ageSeconds": 3600},
                {"type": "PodResizePending", "status": "False", "reason": "Deferred"},
            ]
        }
        self.assertEqual(
            codes(w), {"resize-pending-unalerted", "resize-in-progress-stuck"}
        )


if __name__ == "__main__":
    unittest.main()
