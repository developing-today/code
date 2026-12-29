"""StatefulSet PVC retention policy tests (#27093)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "k8s_statefulset_pvc_retention.py"
spec = importlib.util.spec_from_file_location("k8s_statefulset_pvc_retention", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


def manifest(policy):
    return {
        "kind": "StatefulSet",
        "spec": {"persistentVolumeClaimRetentionPolicy": policy},
    }


class PvcRetentionTest(unittest.TestCase):
    def test_default_policy_passes_when_safe(self):
        policy = {"whenDeleted": "Retain", "whenScaled": "Delete"}
        self.assertEqual(
            mod.check_statefulset(manifest(policy), (1, 32), scale_delete_safe=True),
            [],
        )

    def test_missing_policy_flagged(self):
        findings = mod.check_statefulset({"kind": "StatefulSet", "spec": {}}, (1, 32))
        self.assertTrue(any("explicit" in f for f in findings))

    def test_old_kubernetes_flagged(self):
        policy = {"whenDeleted": "Retain", "whenScaled": "Retain"}
        findings = mod.check_statefulset(manifest(policy), (1, 31))
        self.assertTrue(any("v1.32" in f for f in findings))

    def test_when_deleted_delete_needs_exception(self):
        policy = {"whenDeleted": "Delete", "whenScaled": "Retain"}
        self.assertTrue(mod.check_statefulset(manifest(policy), (1, 32)))
        self.assertEqual(
            mod.check_statefulset(manifest(policy), (1, 32), exception_documented=True),
            [],
        )

    def test_when_scaled_delete_needs_safety(self):
        policy = {"whenDeleted": "Retain", "whenScaled": "Delete"}
        findings = mod.check_statefulset(manifest(policy), (1, 32))
        self.assertTrue(any("verified safe" in f for f in findings))

    def test_scale_down_no_orphans_with_delete(self):
        policy = {"whenDeleted": "Retain", "whenScaled": "Delete"}
        self.assertEqual(
            mod.simulate_scale(policy, 3, 1), {"deleted": [1, 2], "orphaned": []}
        )
        retain = {"whenDeleted": "Retain", "whenScaled": "Retain"}
        self.assertEqual(mod.simulate_scale(retain, 3, 1)["orphaned"], [1, 2])

    def test_delete_retains_data_pvcs(self):
        policy = {"whenDeleted": "Retain", "whenScaled": "Delete"}
        self.assertEqual(
            mod.simulate_delete(policy, 2), {"deleted": [], "retained": [0, 1]}
        )


if __name__ == "__main__":
    unittest.main()
