import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from k8s_kubelet_restart import (ContainerStatus, assess_restart,
                                 endpoints_would_flap, pod_ready)

APP = ContainerStatus("app", True, True, 2)


class KubeletRestartTests(unittest.TestCase):
    def test_preserved_state_is_clean(self):
        self.assertEqual(assess_restart([APP], [APP]), [])

    def test_ready_flap_flagged(self):
        after = [ContainerStatus("app", True, False, 2)]
        errors = assess_restart([APP], after)
        self.assertTrue(any("Ready flapped" in e for e in errors))

    def test_started_loss_flagged(self):
        after = [ContainerStatus("app", False, False, 2)]
        errors = assess_restart([APP], after)
        self.assertTrue(any("Started" in e for e in errors))

    def test_restart_count_change_flagged(self):
        after = [ContainerStatus("app", True, True, 3)]
        self.assertTrue(assess_restart([APP], after))

    def test_real_exit_may_drop_readiness(self):
        after = [ContainerStatus("app", False, False, 3, running=False)]
        errors = assess_restart([APP], after, kubelet_restart_only=False)
        self.assertEqual(errors, [])

    def test_vanished_and_new_containers_flagged(self):
        self.assertTrue(assess_restart([APP], []))
        sidecar = ContainerStatus("side", True, True, 0)
        self.assertTrue(assess_restart([APP], [APP, sidecar]))

    def test_ready_without_started_flagged(self):
        before = [ContainerStatus("app", False, False, 0)]
        after = [ContainerStatus("app", False, True, 0)]
        self.assertTrue(assess_restart(before, after))

    def test_pod_ready_and_flap(self):
        self.assertTrue(pod_ready([APP]))
        self.assertFalse(pod_ready([]))
        after = [ContainerStatus("app", True, False, 2)]
        self.assertTrue(endpoints_would_flap([APP], after))
        self.assertFalse(endpoints_would_flap([APP], [APP]))


if __name__ == "__main__":
    unittest.main()
