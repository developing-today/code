import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from host_switch_pause import Switch, gap_report, percentile


class HostSwitchPauseTest(unittest.TestCase):
    def test_prepare_and_commit_at_acknowledged_boundary(self):
        sw = Switch("packed", "hecs", 1_000_000, memory_budget_kib=200_000)
        self.assertEqual(sw.prepare(target_rss_kib=84_890, ticks_behind=1),
                         "ready")
        self.assertEqual(
            sw.commit(owner="packed", acknowledged_tick=7, current_tick=7),
            "hecs")

    def test_commit_off_boundary_or_by_non_owner_refused(self):
        sw = Switch("packed", "hecs", 1_000_000, memory_budget_kib=200_000)
        sw.prepare(target_rss_kib=84_890, ticks_behind=0)
        with self.assertRaises(ValueError):
            sw.commit(owner="packed", acknowledged_tick=6, current_tick=7)
        with self.assertRaises(ValueError):
            sw.commit(owner="hecs", acknowledged_tick=7, current_tick=7)
        self.assertEqual(sw.state, "ready")

    def test_memory_budget_keeps_source_with_reason(self):
        sw = Switch("packed", "bevy", 1_000_000, memory_budget_kib=100_000)
        self.assertEqual(sw.prepare(target_rss_kib=153_620, ticks_behind=0),
                         "kept-source")
        self.assertIn("exceeds budget", sw.reason)

    def test_falling_behind_keeps_source_with_reason(self):
        sw = Switch("packed", "hecs", 1_000_000, memory_budget_kib=200_000)
        self.assertEqual(sw.prepare(target_rss_kib=84_890, ticks_behind=9),
                         "kept-source")
        self.assertIn("ticks behind", sw.reason)

    def test_interrupted_transfer_leaves_source_authoritative(self):
        sw = Switch("packed", "hecs", 100_000, memory_budget_kib=200_000)
        sw.prepare(target_rss_kib=84_890, ticks_behind=0)
        sw.interrupt()
        self.assertEqual(sw.state, "aborted")
        with self.assertRaises(ValueError):
            sw.commit(owner="packed", acknowledged_tick=1, current_tick=1)

    def test_rapid_double_switch_applies_actions_exactly_once(self):
        first = Switch("packed", "hecs", 10_000, memory_budget_kib=200_000)
        second = Switch("hecs", "bevy", 10_000, memory_budget_kib=200_000)
        applied = []
        for sw in (first, second):
            for action in ("key-1", "touch-1", "key-1", "pause"):
                if sw.apply_action(action):
                    applied.append((sw.destination, action))
        self.assertEqual(len(applied), 6)  # 3 unique per switch, no dupes

    def test_gap_report_judges_populations_against_target(self):
        report = gap_report({10_000: [16.0, 17.0, 16.5, 16.2],
                             100_000: [20.0, 33.0, 40.0],
                             1_000_000: [27.79, 53.11, 72.0]})
        self.assertTrue(report[10_000]["sustainable"])
        self.assertFalse(report[1_000_000]["sustainable"])
        self.assertEqual(report[1_000_000]["max_ms"], 72.0)
        self.assertEqual(percentile([1.0, 2.0, 3.0, 4.0], 50), 2.0)


if __name__ == "__main__":
    unittest.main()
