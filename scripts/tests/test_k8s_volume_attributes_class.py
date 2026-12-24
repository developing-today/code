import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from k8s_volume_attributes_class import evaluate_all, evaluate_pvc  # noqa: E402

NOW = 1_000_000


def pvc(desired="gold", current="silver", mstatus=None, started=None):
    status = {"currentVolumeAttributesClassName": current}
    if mstatus:
        status["modifyVolumeStatus"] = {"status": mstatus}
        if started is not None:
            status["modifyVolumeStatus"]["startedAtEpoch"] = started
    return {"metadata": {"name": "p"},
            "spec": {"volumeAttributesClassName": desired},
            "status": status}


class TestVolumeAttributesClass(unittest.TestCase):
    def test_converged(self):
        self.assertEqual(evaluate_pvc(pvc(current="gold"), NOW),
                         ("converged", []))

    def test_no_class_converged(self):
        self.assertEqual(evaluate_pvc({}, NOW), ("converged", []))

    def test_in_progress_within_grace(self):
        state, found = evaluate_pvc(
            pvc(mstatus="InProgress", started=NOW - 60), NOW)
        self.assertEqual((state, found), ("modifying", []))

    def test_pending_beyond_grace_alerts(self):
        state, found = evaluate_pvc(
            pvc(mstatus="Pending", started=NOW - 3600), NOW)
        self.assertEqual(state, "diverged")
        self.assertIn("grace", found[0])

    def test_infeasible_distinct(self):
        state, found = evaluate_pvc(pvc(mstatus="Infeasible"), NOW)
        self.assertEqual(state, "infeasible")
        self.assertIn("operator action", found[0])

    def test_divergence_no_status_alerts(self):
        state, found = evaluate_pvc(pvc(), NOW)
        self.assertEqual(state, "diverged")
        self.assertIn("controller not acting", found[0])

    def test_unknown_status(self):
        state, found = evaluate_pvc(pvc(mstatus="Exploded"), NOW)
        self.assertEqual(state, "unknown")
        self.assertTrue(found)

    def test_stale_status_when_converged(self):
        state, found = evaluate_pvc(
            pvc(current="gold", mstatus="InProgress"), NOW)
        self.assertEqual(state, "modifying")
        self.assertIn("stale", found[0])

    def test_evaluate_all_aggregates(self):
        by_state, findings = evaluate_all(
            [pvc(current="gold"), pvc(mstatus="Infeasible")], NOW)
        self.assertEqual(by_state["converged"], ["p"])
        self.assertEqual(by_state["infeasible"], ["p"])
        self.assertEqual(len(findings), 1)


if __name__ == "__main__":
    unittest.main()
