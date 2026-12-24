import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
import k8s_rbac_baseline_lint as lint


class RbacBaselineLintTests(unittest.TestCase):
    def binding(self, role="edit", kind="ClusterRoleBinding", annotations=None):
        metadata = {"name": "binding"}
        if annotations is not None:
            metadata["annotations"] = annotations
        return {
            "kind": kind,
            "metadata": metadata,
            "roleRef": {"kind": "ClusterRole", "name": role},
            "subjects": [
                {"kind": "ServiceAccount", "name": "app", "namespace": "app"}
            ],
        }

    def test_cluster_admin_is_flagged(self):
        findings = lint.validate_manifests([self.binding("cluster-admin")])
        self.assertEqual(len(findings), 1)
        self.assertIn("cluster-wide", findings[0])

    def test_admin_and_edit_are_flagged_without_justification(self):
        for role in ("admin", "edit"):
            with self.subTest(role=role):
                self.assertEqual(len(lint.validate_manifests([self.binding(role)])), 1)

    def test_justification_suppresses_edit_but_not_cluster_admin(self):
        annotations = {lint.JUSTIFICATION_ANNOTATION: "controller watches all namespaces"}
        self.assertEqual(
            lint.validate_manifests([self.binding("edit", annotations=annotations)]),
            [],
        )
        self.assertEqual(
            len(
                lint.validate_manifests(
                    [self.binding("cluster-admin", annotations=annotations)]
                )
            ),
            1,
        )

    def test_namespace_scoped_edit_is_allowed(self):
        manifest = self.binding("edit", kind="RoleBinding")
        manifest["metadata"]["namespace"] = "app"
        self.assertEqual(lint.validate_manifests([manifest]), [])

    def test_aggregation_rule_with_static_rules_is_flagged(self):
        manifest = {
            "kind": "ClusterRole",
            "metadata": {"name": "aggregated"},
            "aggregationRule": {"clusterRoleSelectors": []},
            "rules": [{"verbs": ["get"]}],
        }
        findings = lint.validate_manifests([manifest])
        self.assertEqual(len(findings), 1)
        self.assertIn("overwrites static rules", findings[0])

    def test_aggregation_rule_without_static_rules_is_allowed(self):
        manifest = {
            "kind": "ClusterRole",
            "metadata": {"name": "aggregated"},
            "aggregationRule": {"clusterRoleSelectors": [{"matchLabels": {}}]},
        }
        self.assertEqual(lint.validate_manifests([manifest]), [])

    def test_cluster_binding_service_account_needs_namespace(self):
        manifest = self.binding("view")
        del manifest["subjects"][0]["namespace"]
        findings = lint.validate_manifests([manifest])
        self.assertEqual(len(findings), 1)
        self.assertIn("must name its namespace", findings[0])

    def test_cluster_binding_cannot_reference_role(self):
        manifest = self.binding("view")
        manifest["roleRef"]["kind"] = "Role"
        findings = lint.validate_manifests([manifest])
        self.assertTrue(any("must reference a ClusterRole" in f for f in findings))


if __name__ == "__main__":
    unittest.main()
