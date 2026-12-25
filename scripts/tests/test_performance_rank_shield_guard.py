import sys, unittest

sys.path.insert(0, "scripts")
from performance_rank_shield_guard import (
    PerformanceRankShieldGuardSlice,
    validate,
    _sound,
)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([_sound()]), [])

    def test_missing_measured_static(self):
        self.assertTrue(
            any(
                "rank measured statically befor" in x
                for x in validate(
                    [
                        PerformanceRankShieldGuardSlice(
                            "x",
                            measured_static=False,
                            ceilings_explicit=True,
                            trust_tiered=True,
                            auto_degrade=True,
                            fallback_substitute=True,
                            local_threshold=True,
                            worst_metric_wins=True,
                            no_render_before_check=True,
                        )
                    ]
                )
            )
        )

    def test_missing_ceilings_explicit(self):
        self.assertTrue(
            any(
                "explicit rank ceilings require" in x
                for x in validate(
                    [
                        PerformanceRankShieldGuardSlice(
                            "x",
                            measured_static=True,
                            ceilings_explicit=False,
                            trust_tiered=True,
                            auto_degrade=True,
                            fallback_substitute=True,
                            local_threshold=True,
                            worst_metric_wins=True,
                            no_render_before_check=True,
                        )
                    ]
                )
            )
        )

    def test_missing_trust_tiered(self):
        self.assertTrue(
            any(
                "shields tiered by petname trus" in x
                for x in validate(
                    [
                        PerformanceRankShieldGuardSlice(
                            "x",
                            measured_static=True,
                            ceilings_explicit=True,
                            trust_tiered=False,
                            auto_degrade=True,
                            fallback_substitute=True,
                            local_threshold=True,
                            worst_metric_wins=True,
                            no_render_before_check=True,
                        )
                    ]
                )
            )
        )

    def test_missing_auto_degrade(self):
        self.assertTrue(
            any(
                "heavy peers auto-degraded" in x
                for x in validate(
                    [
                        PerformanceRankShieldGuardSlice(
                            "x",
                            measured_static=True,
                            ceilings_explicit=True,
                            trust_tiered=True,
                            auto_degrade=False,
                            fallback_substitute=True,
                            local_threshold=True,
                            worst_metric_wins=True,
                            no_render_before_check=True,
                        )
                    ]
                )
            )
        )

    def test_missing_fallback_substitute(self):
        self.assertTrue(
            any(
                "fallback substitution for untr" in x
                for x in validate(
                    [
                        PerformanceRankShieldGuardSlice(
                            "x",
                            measured_static=True,
                            ceilings_explicit=True,
                            trust_tiered=True,
                            auto_degrade=True,
                            fallback_substitute=False,
                            local_threshold=True,
                            worst_metric_wins=True,
                            no_render_before_check=True,
                        )
                    ]
                )
            )
        )

    def test_missing_local_threshold(self):
        self.assertTrue(
            any(
                "minimum rank threshold is loca" in x
                for x in validate(
                    [
                        PerformanceRankShieldGuardSlice(
                            "x",
                            measured_static=True,
                            ceilings_explicit=True,
                            trust_tiered=True,
                            auto_degrade=True,
                            fallback_substitute=True,
                            local_threshold=False,
                            worst_metric_wins=True,
                            no_render_before_check=True,
                        )
                    ]
                )
            )
        )

    def test_duplicate(self):
        self.assertTrue(validate([_sound(), _sound()]))


if __name__ == "__main__":
    unittest.main()
