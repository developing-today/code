"""Kubernetes toleration linter tests (#27321)."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "k8s_toleration_lint.py"
spec = importlib.util.spec_from_file_location("k8s_toleration_lint", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


def workload(kind, namespace, tolerations):
    return {
        "kind": kind,
        "metadata": {"name": "app", "namespace": namespace},
        "spec": {"template": {"spec": {"tolerations": tolerations}}},
    }


class TolerationLintTest(unittest.TestCase):
    def test_wildcard_on_app_flagged(self):
        doc = workload("Deployment", "prod", [{"operator": "Exists"}])
        self.assertEqual(len(mod.lint_manifest(doc)), 1)

    def test_wildcard_on_system_daemonset_allowed(self):
        doc = workload("DaemonSet", "kube-system", [{"operator": "Exists"}])
        self.assertEqual(mod.lint_manifest(doc), [])

    def test_keyed_exists_not_wildcard(self):
        doc = workload(
            "Deployment",
            "prod",
            [{"key": "dedicated", "operator": "Exists", "effect": "NoSchedule"}],
        )
        self.assertEqual(mod.lint_manifest(doc), [])

    def test_stateful_noexecute_without_seconds_flagged(self):
        doc = workload(
            "StatefulSet",
            "prod",
            [{"key": "node-problem", "operator": "Exists", "effect": "NoExecute"}],
        )
        findings = mod.lint_manifest(doc)
        self.assertEqual(len(findings), 1)
        self.assertIn("tolerationSeconds", findings[0])

    def test_stateful_noexecute_with_seconds_ok(self):
        doc = workload(
            "StatefulSet",
            "prod",
            [
                {
                    "key": "node-problem",
                    "operator": "Exists",
                    "effect": "NoExecute",
                    "tolerationSeconds": 300,
                }
            ],
        )
        self.assertEqual(mod.lint_manifest(doc), [])

    def test_seconds_on_noschedule_flagged(self):
        doc = workload(
            "Deployment",
            "prod",
            [
                {
                    "key": "dedicated",
                    "value": "gpu",
                    "effect": "NoSchedule",
                    "tolerationSeconds": 60,
                }
            ],
        )
        self.assertEqual(len(mod.lint_manifest(doc)), 1)

    def test_list_document_and_non_workload(self):
        doc = {
            "kind": "List",
            "items": [
                workload("Deployment", "prod", [{"operator": "Exists"}]),
                {"kind": "ConfigMap", "metadata": {"name": "c"}},
            ],
        }
        self.assertEqual(len(mod.lint_document(doc)), 1)


if __name__ == "__main__":
    unittest.main()
