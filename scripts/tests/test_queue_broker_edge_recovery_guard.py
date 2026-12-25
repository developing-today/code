import sys, unittest

sys.path.insert(0, "scripts")
import queue_broker_edge_recovery_guard as g


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(g.validate({**g.GOOD, **{}}), [])

    def test_local_probe(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"edge_probe": "localhost"}}),
            ["edge-probe-not-external"],
        )

    def test_masks(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"broker_local_probe_masks_edge": True}}),
            ["local-health-masks-edge"],
        )

    def test_detect_over(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"detect_within_s": 3600}}), ["detect-bound-over"]
        )

    def test_no_restart(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"restart_on_edge_down": False}}),
            ["no-restart-on-edge-down"],
        )

    def test_attempts_over(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"max_restart_attempts": 99}}),
            ["restart-attempts-over-bound"],
        )

    def test_no_escalation(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"escalate_after_failed_restart": "log"}}),
            ["no-escalation-after-restart"],
        )

    def test_local_proof(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"recovery_proof": "broker-local-200"}}),
            ["recovery-proof-not-edge"],
        )


if __name__ == "__main__":
    unittest.main()
