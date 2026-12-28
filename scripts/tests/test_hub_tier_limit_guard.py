import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from hub_tier_limit_guard import BenchHub, validate


def hub(**kw):
    base = dict(hub_id="h1")
    base.update(kw)
    return BenchHub(**base)


class T(unittest.TestCase):
    def test_sound_10x(self):
        self.assertEqual(validate([hub()]), [])

    def test_unknown_tier(self):
        self.assertTrue(validate([hub(tier="100x")]))

    def test_production_default_refused(self):
        self.assertTrue(validate([hub(uses_production_default=True)]))

    def test_cap_below_active_unreachable(self):
        self.assertTrue(validate([hub(max_open_worlds=256)]))
        self.assertEqual(validate([hub(max_open_worlds=1000)]), [])

    def test_tier_sizes_bounded(self):
        self.assertTrue(validate([hub(active_leases=1001)]))
        self.assertTrue(validate([hub(idle_worlds=10001)]))

    def test_1x_tier(self):
        self.assertEqual(
            validate(
                [
                    hub(
                        tier="1x",
                        max_open_worlds=100,
                        idle_worlds=1000,
                        active_leases=100,
                    )
                ]
            ),
            [],
        )

    def test_eviction_kept(self):
        self.assertTrue(validate([hub(eviction_enabled=False)]))
        self.assertTrue(validate([hub(evicts_leased_worlds=True)]))

    def test_limits_recorded(self):
        self.assertTrue(validate([hub(limits_recorded_in_run=False)]))


if __name__ == "__main__":
    unittest.main()
