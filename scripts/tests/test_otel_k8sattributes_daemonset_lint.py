import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from otel_k8sattributes_daemonset_lint import (
    lint_k8sattributes_daemonset,
    deployment_is_scoped,
)


def good():
    return {
        "kind": "DaemonSet",
        "processor": {
            "filter_node_from_env_var": "KUBE_NODE_NAME",
            "passthrough": False,
            "extract_metadata": ["k8s.deployment.name"],
        },
        "env": {"KUBE_NODE_NAME": {"field_ref": "spec.nodeName"}},
        "rbac_rules": [
            {"resources": ["pods"], "verbs": ["get", "list", "watch"]},
            {"resources": ["replicasets"], "verbs": ["get", "list", "watch"]},
        ],
    }


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(lint_k8sattributes_daemonset(good()), [])

    def test_scoped(self):
        self.assertTrue(deployment_is_scoped(good()))

    def test_not_daemonset(self):
        self.assertEqual(
            lint_k8sattributes_daemonset(dict(good(), kind="Deployment")),
            ["not-a-daemonset"],
        )

    def test_unscoped(self):
        r = good()
        r["processor"] = {"extract_metadata": []}
        self.assertIn("unscoped-cluster-wide-watch", lint_k8sattributes_daemonset(r))

    def test_passthrough_ok(self):
        r = good()
        r["processor"] = {
            "passthrough": True,
            "extract_metadata": ["k8s.deployment.name"],
        }
        r["rbac_rules"] = []
        self.assertEqual(lint_k8sattributes_daemonset(r), [])

    def test_both_set(self):
        r = good()
        r["processor"] = dict(r["processor"], passthrough=True)
        self.assertIn(
            "passthrough-and-node-filter-both-set", lint_k8sattributes_daemonset(r)
        )

    def test_env_not_nodename(self):
        r = good()
        r["env"] = {"KUBE_NODE_NAME": {"field_ref": "metadata.name"}}
        self.assertIn(
            "node-env-var-not-from-spec-nodename", lint_k8sattributes_daemonset(r)
        )

    def test_missing_replicasets_rbac(self):
        r = good()
        r["rbac_rules"] = [r["rbac_rules"][0]]
        self.assertIn("missing-replicasets-read-rbac", lint_k8sattributes_daemonset(r))

    def test_missing_pods_rbac(self):
        r = good()
        r["rbac_rules"] = [r["rbac_rules"][1]]
        self.assertIn("missing-pods-read-rbac", lint_k8sattributes_daemonset(r))


if __name__ == "__main__":
    unittest.main()
