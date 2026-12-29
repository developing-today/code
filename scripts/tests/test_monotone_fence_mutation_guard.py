import copy, sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from monotone_fence_mutation_guard import GOOD, validate


class T(unittest.TestCase):
    def bad(self, mut):
        r = copy.deepcopy(GOOD)
        mut(r)
        self.assertTrue(validate(r), r)

    def test_good(self):
        self.assertEqual(validate(GOOD), [])

    def test_fence_flat(self):
        self.bad(lambda r: r.update(fence=8, presented_fence=8))

    def test_fence_reused(self):
        self.bad(lambda r: r.update(fence_reused=True))

    def test_unconditional(self):
        self.bad(lambda r: r.update(mutation_conditional_on_fence=False))

    def test_stale_mutated(self):
        self.bad(lambda r: r.update(presented_fence=8))

    def test_takeover_no_increment(self):
        self.bad(lambda r: r.update(takeover_incremented_fence=False))

    def test_expired_mutated(self):
        self.bad(lambda r: r.update(lease_expired=True))

    def test_refusal_unnamed(self):
        self.bad(lambda r: r.update(refused=True, refusal_named=False))

    def test_unrecorded(self):
        self.bad(lambda r: r.update(mutation_recorded_with_fence=False))

    def test_fence_regressed(self):
        self.bad(lambda r: r.update(fence=7, presented_fence=7))


if __name__ == "__main__":
    unittest.main()
