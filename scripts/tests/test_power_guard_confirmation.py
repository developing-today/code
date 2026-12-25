import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from power_guard_confirmation import Reading, evaluate


def R(ts, pct, charging=False, ac=False):
    return Reading(ts, pct, charging, ac)


class TestPowerGuard(unittest.TestCase):
    def test_sustained_critical_allows_sleep(self):
        v = evaluate([R(0, 5), R(30, 4), R(65, 2)])
        self.assertEqual(v["action"], "allow_sleep")

    def test_single_glitch_sample_holds(self):
        self.assertEqual(evaluate([R(0, 2)])["action"], "hold")

    def test_jump_from_high_holds(self):
        v = evaluate([R(0, 99), R(15, 4), R(30, 3), R(65, 2)])
        # 99% sample is within 60s of an early critical sample only if
        # window checks latest; latest is 65s after, so use tighter case
        v2 = evaluate([R(0, 99), R(10, 4), R(25, 3), R(45, 2)])
        self.assertEqual(v2["action"], "hold")

    def test_ac_online_not_critical(self):
        self.assertEqual(evaluate([R(0, 2, ac=True)])["action"], "not_critical")

    def test_charging_not_critical(self):
        self.assertEqual(evaluate([R(0, 2, charging=True)])["action"], "not_critical")

    def test_above_critical_not_critical(self):
        self.assertEqual(evaluate([R(0, 42)])["action"], "not_critical")

    def test_short_span_holds(self):
        self.assertEqual(evaluate([R(0, 4), R(15, 3), R(30, 2)])["action"], "hold")

    def test_empty_and_invalid_hold(self):
        self.assertEqual(evaluate([])["action"], "hold")
        self.assertEqual(evaluate([R(0, 140)])["action"], "hold")


if __name__ == "__main__":
    unittest.main()
