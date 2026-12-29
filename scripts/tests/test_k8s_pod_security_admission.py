import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from k8s_pod_security_admission import (
    validate_namespace_labels,
    validate_container,
    compliant_labels,
)

GOOD = {
    "runAsNonRoot": True,
    "runAsUser": 10001,
    "seccompProfile": {"type": "RuntimeDefault"},
    "allowPrivilegeEscalation": False,
    "capabilities": {"drop": ["ALL"]},
}


class T(unittest.TestCase):
    def test_compliant_labels(self):
        self.assertEqual(validate_namespace_labels(compliant_labels(32), 32), [])

    def test_stale_version_pin_flagged(self):
        errs = validate_namespace_labels(compliant_labels(31), 32)
        self.assertEqual(len(errs), 3)

    def test_unpinned_latest_flagged(self):
        labels = compliant_labels(32)
        labels["pod-security.kubernetes.io/enforce-version"] = "latest"
        self.assertTrue(validate_namespace_labels(labels, 32))

    def test_wrong_levels_flagged(self):
        labels = compliant_labels(32)
        labels["pod-security.kubernetes.io/enforce"] = "privileged"
        labels["pod-security.kubernetes.io/warn"] = "baseline"
        self.assertEqual(len(validate_namespace_labels(labels, 32)), 2)

    def test_good_container(self):
        self.assertEqual(validate_container("app", GOOD), [])

    def test_root_uid_flagged(self):
        bad = dict(GOOD, runAsUser=0)
        self.assertTrue(any("runAsUser" in e for e in validate_container("app", bad)))

    def test_named_user_flagged(self):
        bad = dict(GOOD, runAsUser="nobody")
        self.assertTrue(validate_container("app", bad))

    def test_missing_seccomp_and_caps_flagged(self):
        errs = validate_container(
            "app",
            {
                "runAsNonRoot": True,
                "runAsUser": 1000,
                "allowPrivilegeEscalation": False,
            },
        )
        self.assertTrue(any("seccomp" in e for e in errs))
        self.assertTrue(any("capabilities" in e for e in errs))


if __name__ == "__main__":
    unittest.main()
