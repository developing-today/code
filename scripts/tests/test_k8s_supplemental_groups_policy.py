import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from k8s_supplemental_groups_policy import (
    declared_groups,
    runtime_supports_strict,
    shared_volumes,
    validate_pod,
)


def pod(policy=None, volumes=None, groups=None):
    spec = {
        "volumes": volumes if volumes is not None else [{"name": "data", "nfs": {"server": "nas", "path": "/share"}}],
        "containers": [{"name": "app"}],
        "securityContext": {},
    }
    if policy is not None:
        spec["securityContext"]["supplementalGroupsPolicy"] = policy
    if groups is not None:
        spec["securityContext"]["supplementalGroups"] = groups
    return spec


class SupplementalGroupsPolicyTest(unittest.TestCase):
    def test_shared_volume_detection(self):
        self.assertEqual(["data"], shared_volumes(pod()))
        self.assertEqual(
            [],
            shared_volumes(pod(volumes=[{"name": "scratch", "emptyDir": {}}])),
        )
        host = pod(volumes=[{"name": "h", "hostPath": {"path": "/srv"}}])
        self.assertEqual(["h"], shared_volumes(host))

    def test_shared_volume_requires_strict(self):
        codes = {f["code"] for f in validate_pod(pod())}
        self.assertIn("shared-volume-not-strict", codes)
        codes = {f["code"] for f in validate_pod(pod(policy="Merge"))}
        self.assertIn("shared-volume-not-strict", codes)
        self.assertEqual([], validate_pod(pod(policy="Strict")))

    def test_non_shared_volume_may_merge(self):
        spec = pod(
            policy="Merge",
            volumes=[{"name": "scratch", "emptyDir": {}}],
        )
        self.assertEqual([], validate_pod(spec))

    def test_bad_policy_value(self):
        codes = {f["code"] for f in validate_pod(pod(policy="strict"))}
        self.assertIn("bad-policy-value", codes)

    def test_implicit_group_dependency_under_strict(self):
        spec = pod(policy="Strict", groups=[1000])
        findings = validate_pod(
            spec, status_supplemental_groups=[1000, 2000]
        )
        self.assertEqual(
            ["implicit-group-dependency"], [f["code"] for f in findings]
        )
        self.assertEqual(
            [],
            validate_pod(spec, status_supplemental_groups=[1000]),
        )

    def test_implicit_groups_warn_under_merge(self):
        spec = pod(
            policy="Merge",
            volumes=[{"name": "scratch", "emptyDir": {}}],
            groups=[1000],
        )
        findings = validate_pod(
            spec, status_supplemental_groups=[1000, 2000]
        )
        self.assertEqual("warning", findings[0]["severity"])
        self.assertEqual("implicit-groups-merged", findings[0]["code"])

    def test_declared_groups_include_fs_and_run_as(self):
        spec = pod(policy="Strict", groups=[1000])
        spec["securityContext"]["fsGroup"] = 3000
        spec["containers"][0]["securityContext"] = {"runAsGroup": 4000}
        self.assertEqual({1000, 3000, 4000}, declared_groups(spec))

    def test_runtime_support_versions(self):
        self.assertTrue(runtime_supports_strict("containerd", "2.0.1"))
        self.assertFalse(runtime_supports_strict("containerd", "1.7.20"))
        self.assertTrue(runtime_supports_strict("cri-o", "v1.31.0"))
        self.assertFalse(runtime_supports_strict("cri-o", "1.30.9"))
        self.assertFalse(runtime_supports_strict("docker", "27.0"))
        findings = validate_pod(
            pod(policy="Strict"),
            runtime="containerd",
            runtime_version="1.7.0",
        )
        self.assertEqual(["runtime-too-old"], [f["code"] for f in findings])


if __name__ == "__main__":
    unittest.main()
