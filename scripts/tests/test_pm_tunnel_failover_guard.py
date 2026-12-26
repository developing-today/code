import sys, unittest

sys.path.insert(0, "scripts")
import pm_tunnel_failover_guard as g


class T(unittest.TestCase):
    def v(self, **k):
        return g.validate({**g.GOOD, **k})

    def test_good(self):
        self.assertEqual(self.v(), [])

    def test_both(self):
        self.assertEqual(self.v(serving="both"), ["serving-tier-invalid"])

    def test_split(self):
        self.assertEqual(self.v(writes_on_both=True), ["split-brain-writes"])

    def test_unprobed(self):
        self.assertEqual(
            self.v(
                serving="tailscale", primary_healthy=False, probe_before_failover=False
            ),
            ["failover-unprobed"],
        )

    def test_healthy(self):
        self.assertEqual(
            self.v(serving="tailscale"), ["failover-while-primary-healthy"]
        )

    def test_hysteresis(self):
        self.assertEqual(
            self.v(failback_hysteresis_s=0), ["failback-hysteresis-missing"]
        )

    def test_ttl(self):
        self.assertEqual(self.v(dns_ttl_s=3600), ["dns-ttl-unbounded"])

    def test_auth(self):
        self.assertEqual(
            self.v(fallback_authenticated=False), ["fallback-unauthenticated"]
        )


if __name__ == "__main__":
    unittest.main()
