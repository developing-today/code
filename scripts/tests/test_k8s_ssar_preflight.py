"""SelfSubjectAccessReview preflight tests (#25938)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "k8s_ssar_preflight.py"
spec = importlib.util.spec_from_file_location("k8s_ssar_preflight", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)

P = mod.RequiredPermission


class SsarPreflightTest(unittest.TestCase):
    def test_review_object_shape(self):
        review = mod.build_review(P("list", "pods", namespace="prod"))
        self.assertEqual(review["kind"], "SelfSubjectAccessReview")
        attrs = review["spec"]["resourceAttributes"]
        self.assertEqual(attrs["verb"], "list")
        self.assertEqual(attrs["namespace"], "prod")
        self.assertNotIn("subresource", attrs)

    def test_cluster_scoped_review_omits_namespace(self):
        attrs = mod.build_review(P("get", "nodes"))["spec"]["resourceAttributes"]
        self.assertNotIn("namespace", attrs)

    def test_all_allowed_passes(self):
        required = [P("list", "pods"), P("watch", "pods")]
        mod.preflight(required, lambda p: True)  # no raise

    def test_denied_fails_fast_naming_missing(self):
        required = [P("list", "pods", namespace="prod"), P("delete", "secrets")]
        with self.assertRaises(PermissionError) as ctx:
            mod.preflight(required, lambda p: p.verb == "list")
        self.assertIn("delete secrets", str(ctx.exception))
        self.assertNotIn("list pods", str(ctx.exception))

    def test_unanswered_counts_as_denied(self):
        missing = mod.missing_permissions([P("get", "configmaps")], {})
        self.assertEqual(len(missing), 1)

    def test_diagnostic_is_actionable(self):
        text = mod.diagnostic([P("update", "deployments", "apps", "prod", "status")])
        self.assertIn("update deployments/status (apps) in namespace prod", text)
        self.assertIn("RBAC", text)


if __name__ == "__main__":
    unittest.main()
