import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tunnel_watchdog_guard import Sample, evaluate, failing_layer


class T(unittest.TestCase):
    def test_healthy(self):
        self.assertEqual(evaluate([Sample(0, True, True, True)])[0], "ok")

    def test_short_outage_waits(self):
        s = [Sample(0, False, True, False), Sample(600, False, True, False)]
        self.assertEqual(evaluate(s)[0], "ok")

    def test_long_outage_restarts(self):
        s = [Sample(0, False, True, False), Sample(1000, False, True, False)]
        self.assertEqual(evaluate(s)[0], "restart")

    def test_persists_after_restart_pages_with_layer(self):
        s = [Sample(0, False, True, False), Sample(2000, False, True, False)]
        action, why = evaluate(s, restart_attempted_ts=1000)
        self.assertEqual(action, "page")
        self.assertIn("edge", why)

    def test_probe_blind_named(self):
        self.assertEqual(failing_layer(Sample(0, False, True, True)), "probe-blind")
        s = [Sample(0, False, True, True), Sample(2000, False, True, True)]
        self.assertIn("probe-blind", evaluate(s, restart_attempted_ts=1000)[1])

    def test_origin_layer(self):
        self.assertEqual(failing_layer(Sample(0, False, False, False)), "origin")

    def test_watchdog_down_pages(self):
        s = [Sample(5000, True, True, True)]
        action, why = evaluate(s, watchdog_heartbeat_ts=0)
        self.assertEqual(action, "page")
        self.assertIn("watchdog-down", why)

    def test_recovery_resets(self):
        s = [Sample(0, False, True, False), Sample(5000, True, True, True)]
        self.assertEqual(evaluate(s)[0], "ok")


if __name__ == "__main__":
    unittest.main()
