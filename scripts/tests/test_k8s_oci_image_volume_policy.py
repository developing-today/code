import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import k8s_oci_image_volume_policy as policy  # noqa: E402

APPROVED = ["registry.internal.example"]
DIGEST = "a" * 64


def codes(findings):
    return {f.code for f in findings}


def good_policy():
    return {
        "apiVersion": "admissionregistration.k8s.io/v1",
        "kind": "ValidatingAdmissionPolicy",
        "spec": {
            "failurePolicy": "Fail",
            "matchConstraints": {
                "resourceRules": [
                    {
                        "apiGroups": [""],
                        "apiVersions": ["v1"],
                        "operations": ["CREATE", "UPDATE"],
                        "resources": ["pods"],
                    }
                ]
            },
            "validations": [
                {
                    "expression": (
                        "object.spec.volumes.all(v, !has(v.image) || "
                        "v.image.reference.startsWith("
                        "'registry.internal.example/') && "
                        "v.image.reference.contains('@sha256:'))"
                    ),
                    "message": "image volumes must be digest-pinned internal images",
                }
            ],
        },
    }


class OciImageVolumePolicyTest(unittest.TestCase):
    def test_good_policy_passes(self):
        self.assertEqual(policy.validate_policy(good_policy(), APPROVED), [])

    def test_fail_open_policy_rejected(self):
        bad = good_policy()
        bad["spec"]["failurePolicy"] = "Ignore"
        self.assertIn("failure-policy", codes(policy.validate_policy(bad, APPROVED)))

    def test_policy_must_select_pods(self):
        bad = good_policy()
        bad["spec"]["matchConstraints"]["resourceRules"][0]["resources"] = [
            "configmaps"
        ]
        self.assertIn("match-constraints", codes(policy.validate_policy(bad, APPROVED)))

    def test_cel_must_name_approved_registry(self):
        bad = good_policy()
        bad["spec"]["validations"][0]["expression"] = (
            "object.spec.volumes.all(v, has(v.image.reference))"
        )
        found = codes(policy.validate_policy(bad, APPROVED))
        self.assertIn("cel-registry-missing", found)
        self.assertIn("cel-digest-missing", found)

    def test_digest_pinned_internal_reference_passes(self):
        ref = f"registry.internal.example/tools/model:v1@sha256:{DIGEST}"
        self.assertEqual(policy.check_image_reference(ref, APPROVED), [])

    def test_unapproved_and_implicit_docker_io_rejected(self):
        self.assertIn(
            "registry-not-approved",
            codes(
                policy.check_image_reference(f"ghcr.io/x/y@sha256:{DIGEST}", APPROVED)
            ),
        )
        self.assertIn(
            "registry-not-approved",
            codes(
                policy.check_image_reference(f"library/nginx@sha256:{DIGEST}", APPROVED)
            ),
        )

    def test_latest_and_tag_only_rejected_in_production(self):
        found = codes(
            policy.check_image_reference(
                "registry.internal.example/tools/model:latest", APPROVED
            )
        )
        self.assertIn("latest-tag", found)
        self.assertIn("digest-required", found)

    def test_tag_only_allowed_outside_production(self):
        self.assertEqual(
            policy.check_image_reference(
                "registry.internal.example/tools/model:v1", APPROVED, production=False
            ),
            [],
        )


if __name__ == "__main__":
    unittest.main()
