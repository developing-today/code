import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from midway_simulation_oracle_guard import SimSlice, validate


def make(**kw):
    base = dict(game_id="x1")
    base.update(kw)
    return SimSlice(**base)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([make()]), [])

    def test_scalar_reference_first(self):
        self.assertTrue(validate([make(scalar_reference_first=False)]))

    def test_deterministic_state_hash(self):
        self.assertTrue(validate([make(deterministic_state_hash=False)]))

    def test_tick_cost_median_p95_measured(self):
        self.assertTrue(validate([make(tick_cost_median_p95_measured=False)]))

    def test_entity_count_memory_host_recorded(self):
        self.assertTrue(validate([make(entity_count_memory_host_recorded=False)]))

    def test_fast_path_after_measurement(self):
        self.assertTrue(validate([make(fast_path_after_measurement=False)]))

    def test_oracle_agreement_seeded(self):
        self.assertTrue(validate([make(oracle_agreement_seeded=False)]))

    def test_deterministic_replay(self):
        self.assertTrue(validate([make(deterministic_replay=False)]))


if __name__ == "__main__":
    unittest.main()
