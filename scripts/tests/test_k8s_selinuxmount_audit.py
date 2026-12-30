import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from k8s_selinuxmount_audit import (
    audit_selinuxmount_readiness,
    gate_may_be_enabled,
    CONFLICT_METRIC,
)


def good():
    return {
        "selinux_enforcing": True,
        "feature_gate_enabled": False,
        "warning_controller_enabled": True,
        "metric_name": CONFLICT_METRIC,
        "metric_value": 1,
        "conflicts": [
            {
                "volume": "data",
                "pods": ["a", "b"],
                "levels": ["s0:c1", "s0:c2"],
                "se_linux_change_policy": "Recursive",
            }
        ],
    }


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(audit_selinuxmount_readiness(good()), [])

    def test_gate_may_enable(self):
        self.assertTrue(gate_may_be_enabled(good()))

    def test_not_enforcing(self):
        self.assertIn(
            "selinux-not-enforcing",
            audit_selinuxmount_readiness(dict(good(), selinux_enforcing=False)),
        )

    def test_controller_off(self):
        self.assertIn(
            "warning-controller-not-enabled",
            audit_selinuxmount_readiness(
                dict(good(), warning_controller_enabled=False)
            ),
        )

    def test_metric_wrong(self):
        self.assertIn(
            "conflict-metric-not-inspected",
            audit_selinuxmount_readiness(dict(good(), metric_name="other")),
        )

    def test_count_mismatch(self):
        self.assertIn(
            "conflict-count-mismatch",
            audit_selinuxmount_readiness(dict(good(), metric_value=3)),
        )

    def test_mount_option_blocked(self):
        r = good()
        r["conflicts"] = [dict(r["conflicts"][0], se_linux_change_policy="MountOption")]
        self.assertIn(
            "recursive-policy-or-align-levels:data", audit_selinuxmount_readiness(r)
        )

    def test_aligned_levels_ok(self):
        r = good()
        r["conflicts"] = [
            dict(
                r["conflicts"][0],
                levels=["s0:c1", "s0:c1"],
                se_linux_change_policy="MountOption",
            )
        ]
        self.assertEqual(audit_selinuxmount_readiness(r), [])

    def test_gate_on_with_blockers(self):
        r = good()
        r["feature_gate_enabled"] = True
        r["conflicts"] = [dict(r["conflicts"][0], se_linux_change_policy=None)]
        self.assertIn(
            "gate-enabled-with-unresolved-conflicts", audit_selinuxmount_readiness(r)
        )


if __name__ == "__main__":
    unittest.main()
