import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pool_rung_ab_test_guard import RungTest, validate


def make(**kw):
    base = dict(test_id="t1")
    base.update(kw)
    return RungTest(**base)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([make()]), [])

    def test_controlled(self):
        self.assertTrue(validate([make(via_controlled_test_mechanism=False)]))

    def test_steward(self):
        self.assertTrue(validate([make(via_steward_pr_path=False)]))

    def test_same_door_window(self):
        self.assertTrue(validate([make(same_window=False)]))

    def test_both_halves(self):
        self.assertTrue(validate([make(both_halves_reported=False)]))

    def test_reliability_parity(self):
        self.assertTrue(validate([make(candidate_success_pct=98.0)]))

    def test_throughput(self):
        self.assertTrue(validate([make(throughput_ratio=1.0)]))

    def test_intelligence_stated(self):
        self.assertTrue(validate([make(intelligence_delta_stated=False)]))


if __name__ == "__main__":
    unittest.main()
