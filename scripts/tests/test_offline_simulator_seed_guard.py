import copy, sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from offline_simulator_seed_guard import GOOD, validate


class T(unittest.TestCase):
    def bad(self, mut):
        r = copy.deepcopy(GOOD)
        mut(r)
        self.assertTrue(validate(r), r)

    def test_good(self):
        self.assertEqual(validate(GOOD), [])

    def test_no_seed(self):
        self.bad(lambda r: r.update(seed=None))

    def test_one_run(self):
        self.bad(lambda r: r.update(runs=r["runs"][:1]))

    def test_divergent(self):
        self.bad(lambda r: r["runs"][1].update(trace_hash="xyz"))

    def test_wall_clock(self):
        self.bad(lambda r: r.update(uses_wall_clock=True))

    def test_network(self):
        self.bad(lambda r: r.update(uses_network=True))

    def test_no_fixture(self):
        self.bad(lambda r: r.update(fixture_version=None))

    def test_no_model(self):
        self.bad(lambda r: r.update(reference_model_version=None))

    def test_unnamed_divergence(self):
        self.bad(lambda r: r.update(divergence=True))


if __name__ == "__main__":
    unittest.main()
