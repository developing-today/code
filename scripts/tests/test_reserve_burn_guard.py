import importlib.util
import pathlib
import sys
import unittest

_spec = importlib.util.spec_from_file_location(
    "reserve_burn_guard",
    pathlib.Path(__file__).resolve().parents[1] / "reserve_burn_guard.py",
)
guard = importlib.util.module_from_spec(_spec)
sys.modules[_spec.name] = guard
_spec.loader.exec_module(guard)


def reading(pool, pct):
    return {"pool": pool, "weekly_used_pct": pct}


class ReserveBurnGuardTest(unittest.TestCase):
    def test_held_reserve_burn_is_flagged(self):
        # The #8925 shape: alternate 81 -> 97 while main stays flat.
        findings = guard.evaluate(
            [reading("openai.alternate", 81), reading("openai.main", 39)],
            [reading("openai.alternate", 97), reading("openai.main", 39)],
            ["openai.alternate"],
        )
        self.assertEqual(len(findings), 1)
        self.assertEqual(findings[0].pool, "openai.alternate")
        self.assertEqual(findings[0].delta_pp, 16.0)
        self.assertEqual(findings[0].action, "file_issue_same_pass")

    def test_absorber_move_is_ignored(self):
        findings = guard.evaluate(
            [reading("openai.alternate", 81), reading("openai.main", 39)],
            [reading("openai.alternate", 81), reading("openai.main", 63)],
            ["openai.alternate"],
        )
        self.assertEqual(findings, [])

    def test_exactly_threshold_is_flagged_below_is_not(self):
        at = guard.evaluate([reading("r", 10)], [reading("r", 15)], ["r"])
        below = guard.evaluate([reading("r", 10)], [reading("r", 14.9)], ["r"])
        self.assertEqual(len(at), 1)
        self.assertEqual(below, [])

    def test_reset_decrease_is_not_a_burn(self):
        findings = guard.evaluate([reading("r", 97)], [reading("r", 3)], ["r"])
        self.assertEqual(findings, [])

    def test_custom_threshold(self):
        findings = guard.evaluate(
            [reading("r", 10)], [reading("r", 13)], ["r"], threshold_pp=2.5
        )
        self.assertEqual(len(findings), 1)

    def test_missing_held_reserve_reading_fails_closed(self):
        with self.assertRaises(ValueError):
            guard.evaluate([reading("r", 10)], [reading("other", 10)], ["r"])

    def test_drifted_percentage_fails_closed(self):
        for bad in ("81", None, True, float("nan"), 101, -1):
            with self.assertRaises(ValueError, msg=repr(bad)):
                guard.evaluate([reading("r", 10)], [reading("r", bad)], ["r"])

    def test_duplicate_pool_reading_fails_closed(self):
        with self.assertRaises(ValueError):
            guard.evaluate(
                [reading("r", 10), reading("r", 11)], [reading("r", 20)], ["r"]
            )



class FiveHourWindowTest(unittest.TestCase):
    def test_five_hour_wall_flagged_when_weekly_move_is_small(self):
        # Reserve near its weekly ceiling walls on the 5h window with a
        # weekly move under threshold: still a same-pass filing.
        prev = [{"pool": "r", "weekly_used_pct": 97, "five_hour_used_pct": 1}]
        cur = [{"pool": "r", "weekly_used_pct": 100, "five_hour_used_pct": 100}]
        findings = guard.evaluate(prev, cur, ["r"])
        self.assertEqual(len(findings), 1)
        self.assertEqual(findings[0].window, "five_hour")
        self.assertEqual(findings[0].delta_pp, 99.0)

    def test_both_windows_can_flag(self):
        prev = [{"pool": "r", "weekly_used_pct": 81, "five_hour_used_pct": 1}]
        cur = [{"pool": "r", "weekly_used_pct": 97, "five_hour_used_pct": 100}]
        windows = [f.window for f in guard.evaluate(prev, cur, ["r"])]
        self.assertEqual(windows, ["weekly", "five_hour"])

    def test_one_sided_five_hour_reading_fails_closed(self):
        prev = [{"pool": "r", "weekly_used_pct": 10, "five_hour_used_pct": 1}]
        cur = [{"pool": "r", "weekly_used_pct": 10}]
        with self.assertRaises(ValueError):
            guard.evaluate(prev, cur, ["r"])
        with self.assertRaises(ValueError):
            guard.evaluate(cur, prev, ["r"])

    def test_drifted_five_hour_percentage_fails_closed(self):
        prev = [{"pool": "r", "weekly_used_pct": 10, "five_hour_used_pct": 1}]
        for bad in ("50", True, float("nan"), 101):
            cur = [{"pool": "r", "weekly_used_pct": 10, "five_hour_used_pct": bad}]
            with self.assertRaises(ValueError, msg=repr(bad)):
                guard.evaluate(prev, cur, ["r"])

    def test_pool_names_are_normalized(self):
        findings = guard.evaluate(
            [reading(" openai.alternate ", 81)],
            [reading("openai.alternate", 97)],
            [" openai.alternate"],
        )
        self.assertEqual(len(findings), 1)
        self.assertEqual(findings[0].pool, "openai.alternate")
        with self.assertRaises(ValueError):
            guard.evaluate(
                [reading("r", 10), reading(" r ", 11)], [reading("r", 20)], ["r"]
            )


    def test_pool_case_cannot_evade_held_list(self):
        findings = guard.evaluate(
            [reading("OpenAI.Alternate", 81)],
            [reading("OPENAI.ALTERNATE", 97)],
            ["openai.alternate"],
        )
        self.assertEqual(len(findings), 1)
        with self.assertRaises(ValueError):
            guard.evaluate(
                [reading("r", 10), reading("R", 11)], [reading("r", 20)], ["r"]
            )

    def test_threshold_above_100_fails_closed(self):
        # Percentages are bounded to 0..100, so a >100pp threshold
        # would silently disable the guard forever.
        for bad in (100.1, 1000, float("inf")):
            with self.assertRaises(ValueError, msg=repr(bad)):
                guard.evaluate(
                    [reading("r", 0)], [reading("r", 100)], ["r"],
                    threshold_pp=bad,
                )


if __name__ == "__main__":
    unittest.main()
