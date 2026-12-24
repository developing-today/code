import sys, os, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from k8s_limited_swap_preflight import validate_preflight, self_check

NODE = {
    "swap_behavior": "LimitedSwap",
    "cgroup_version": 2,
    "tmpfs_noswap": True,
    "swap_total_bytes": 1 << 30,
}


def pod(**kw):
    p = {
        "name": "a",
        "latency_sensitive": True,
        "qos": "Guaranteed",
        "resources": {"requests": {"memory": "1Gi"}, "limits": {"memory": "1Gi"}},
    }
    p.update(kw)
    return p


class T(unittest.TestCase):
    def test_self(self):
        self.assertTrue(self_check())

    def test_ok(self):
        self.assertEqual(validate_preflight(NODE, [pod()]), [])

    def test_cgroup_v1(self):
        self.assertTrue(
            any(
                "cgroup v2" in f
                for f in validate_preflight({**NODE, "cgroup_version": 1}, [])
            )
        )

    def test_tmpfs_noswap(self):
        self.assertTrue(validate_preflight({**NODE, "tmpfs_noswap": False}, []))

    def test_no_swap(self):
        self.assertTrue(validate_preflight({**NODE, "swap_total_bytes": 0}, []))

    def test_wrong_behavior(self):
        self.assertTrue(validate_preflight({**NODE, "swap_behavior": "NoSwap"}, []))

    def test_burstable_latency_pod(self):
        p = pod(
            qos="Burstable",
            resources={"requests": {"memory": "512Mi"}, "limits": {"memory": "1Gi"}},
        )
        self.assertTrue(any("Guaranteed" in f for f in validate_preflight(NODE, [p])))

    def test_equal_req_limit_ok_and_non_latency_ignored(self):
        p = pod(qos="Burstable")
        self.assertEqual(validate_preflight(NODE, [p]), [])
        q = pod(latency_sensitive=False, qos="BestEffort", resources={})
        self.assertEqual(validate_preflight(NODE, [q]), [])


if __name__ == "__main__":
    unittest.main()
