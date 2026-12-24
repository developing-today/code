import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from k8s_pod_ready_diagnostics import diagnose_pod, summarize_rollout


def pod(conditions, phase="Running", waiting=None):
    status = {
        "phase": phase,
        "conditions": [
            {"type": kind, "status": value}
            for kind, value in conditions.items()
        ],
    }
    if waiting:
        status["containerStatuses"] = [
            {"state": {"waiting": {"reason": waiting}}}
        ]
    return {"status": status}


BASE = {"PodScheduled": "True", "PodReadyToStartContainers": "True"}


class PodReadyDiagnosticsTest(unittest.TestCase):
    def test_ready_pod(self):
        result = diagnose_pod(pod({**BASE, "Ready": "True"}))
        self.assertEqual("ready", result["category"])

    def test_sandbox_stall_distinct_from_init(self):
        result = diagnose_pod(
            pod(
                {
                    "PodScheduled": "True",
                    "PodReadyToStartContainers": "False",
                    "Initialized": "False",
                }
            )
        )
        self.assertEqual("sandbox-stall", result["category"])
        self.assertIn("CNI/sandbox", result["detail"])

    def test_init_container_failure(self):
        result = diagnose_pod(
            pod({**BASE, "Initialized": "False"}, waiting="CrashLoopBackOff")
        )
        self.assertEqual("init-container", result["category"])
        self.assertIn("CrashLoopBackOff", result["detail"])

    def test_container_startup_image_pull(self):
        result = diagnose_pod(
            pod(
                {
                    **BASE,
                    "Initialized": "True",
                    "ContainersReady": "False",
                },
                waiting="ImagePullBackOff",
            )
        )
        self.assertEqual("container-startup", result["category"])
        self.assertIn("ImagePullBackOff", result["detail"])

    def test_missing_condition_is_unknown_not_stall(self):
        result = diagnose_pod(
            pod({"PodScheduled": "True", "Initialized": "False"})
        )
        self.assertEqual("unknown-no-condition", result["category"])
        self.assertIn("older kubelet", result["detail"])

    def test_unscheduled_and_terminal_phases(self):
        self.assertEqual(
            "unscheduled",
            diagnose_pod(pod({"PodScheduled": "False"}, phase="Pending"))[
                "category"
            ],
        )
        self.assertEqual(
            "failed", diagnose_pod(pod({}, phase="Failed"))["category"]
        )
        self.assertEqual(
            "succeeded",
            diagnose_pod(pod({}, phase="Succeeded"))["category"],
        )

    def test_rollout_summary_counts(self):
        pods = [
            pod({**BASE, "Ready": "True"}),
            pod(
                {
                    "PodScheduled": "True",
                    "PodReadyToStartContainers": "False",
                }
            ),
            pod({**BASE, "Initialized": "False"}),
            pod({"PodScheduled": "True"}),
        ]
        summary = summarize_rollout(pods)
        self.assertEqual(4, summary["total"])
        self.assertEqual(1, summary["ready"])
        self.assertEqual(1, summary["sandbox-stall"])
        self.assertEqual(1, summary["init-container"])
        self.assertEqual(1, summary["unknown-no-condition"])
        self.assertEqual(2, summary["stalled"])


if __name__ == "__main__":
    unittest.main()
