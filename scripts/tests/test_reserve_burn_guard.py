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


if __name__ == "__main__":
    unittest.main()
