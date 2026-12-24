import os
import sys
import unittest

sys.path.insert(
    0, os.path.join(os.path.dirname(__file__), "..")
)

from k8s_namespace_lint import validate_manifest, validate_namespace_name


def manifest(name, labels=None):
    return {
        "kind": "Namespace",
        "metadata": {"name": name, "labels": labels or {}},
    }


class NamespaceLintTests(unittest.TestCase):
    def test_plain_name_passes(self):
        self.assertEqual(validate_namespace_name("team-payments"), [])
        self.assertEqual(validate_manifest(manifest("prod")), [])

    def test_reserved_kube_prefix_rejected(self):
        errors = validate_namespace_name("kube-custom")
        self.assertTrue(any("reserved" in e for e in errors))

    def test_uppercase_and_underscore_rejected(self):
        self.assertTrue(validate_namespace_name("Team_Payments"))

    def test_leading_trailing_dash_rejected(self):
        self.assertTrue(validate_namespace_name("-prod"))
        self.assertTrue(validate_namespace_name("prod-"))

    def test_dot_is_subdomain_not_label(self):
        errors = validate_namespace_name("team.payments")
        self.assertTrue(any("dot" in e for e in errors))

    def test_over_63_chars_rejected(self):
        self.assertTrue(validate_namespace_name("a" * 64))
        self.assertEqual(validate_namespace_name("a" * 63), [])

    def test_reserved_label_prefix_rejected(self):
        findings = validate_manifest(
            manifest("prod", {"kubernetes.io/custom": "x"})
        )
        self.assertTrue(any("reserved" in f for f in findings))

    def test_metadata_name_label_must_match(self):
        self.assertEqual(
            validate_manifest(
                manifest(
                    "prod", {"kubernetes.io/metadata.name": "prod"}
                )
            ),
            [],
        )
        findings = validate_manifest(
            manifest("prod", {"kubernetes.io/metadata.name": "other"})
        )
        self.assertTrue(findings)


if __name__ == "__main__":
    unittest.main()
