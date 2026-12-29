import sys, os, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from k8s_stop_signal_audit import audit_container, audit_pod, self_check


class T(unittest.TestCase):
    def test_self(self):
        self.assertTrue(self_check())

    def test_shell_sleep(self):
        c = {
            "name": "a",
            "lifecycle": {"preStop": {"exec": {"command": ["sh", "-c", "sleep 5"]}}},
        }
        self.assertTrue(any("native" in f for f in audit_container(c)))

    def test_distroless_exec(self):
        c = {
            "name": "a",
            "distroless": True,
            "lifecycle": {"preStop": {"exec": {"command": ["/bin/true"]}}},
        }
        self.assertTrue(any("distroless" in f for f in audit_container(c)))

    def test_zero_sleep_ok(self):
        c = {"name": "a", "lifecycle": {"preStop": {"sleep": {"seconds": 0}}}}
        self.assertEqual(audit_container(c), [])

    def test_negative_sleep(self):
        c = {"name": "a", "lifecycle": {"preStop": {"sleep": {"seconds": -1}}}}
        self.assertTrue(audit_container(c))

    def test_sigkill_stop(self):
        c = {"name": "a", "lifecycle": {"stopSignal": "SIGKILL"}}
        self.assertTrue(any("cannot be handled" in f for f in audit_container(c)))

    def test_runtime_mismatch(self):
        c = {"name": "a", "runtimeStopSignal": "SIGQUIT", "lifecycle": {}}
        self.assertTrue(audit_container(c))
        c["lifecycle"] = {"stopSignal": "SIGTERM"}
        self.assertTrue(audit_container(c))

    def test_restart_all_needs_ack(self):
        pod = {
            "containers": [
                {
                    "name": "a",
                    "restartPolicyRules": [
                        {
                            "action": "RestartAllContainers",
                            "exitCodes": {"operator": "In", "values": [1]},
                        }
                    ],
                }
            ]
        }
        self.assertTrue(audit_pod(pod))
        pod["annotations"] = {"restart-all-containers-acknowledged": "true"}
        self.assertEqual(audit_pod(pod), [])


if __name__ == "__main__":
    unittest.main()
