"""FLSM guard vs leveled compaction tests (#27086)."""
import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "flsm_compaction_bench.py"
spec = importlib.util.spec_from_file_location("flsm_compaction_bench", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class FlsmTest(unittest.TestCase):
    def test_deterministic(self):
        self.assertEqual(mod.simulate("guard", 5000),
                         mod.simulate("guard", 5000))

    def test_guard_higher_throughput_worse_max(self):
        g, l = mod.simulate("guard"), mod.simulate("leveled")
        self.assertGreater(g["throughput_wps"], l["throughput_wps"])
        self.assertGreater(g["max_ms"], l["max_ms"])

    def test_leveled_bounded_p99(self):
        self.assertLess(mod.simulate("leveled")["p99_ms"], 5.0)

    def test_recommend_under_slo(self):
        r = mod.recommend(p99_slo_ms=5.0)
        self.assertIn(r["recommendation"], ("guard", "leveled"))
        self.assertLessEqual(r[r["recommendation"]]["p99_ms"], 5.0)

    def test_recommend_none_when_slo_impossible(self):
        r = mod.recommend(p99_slo_ms=0.01)
        self.assertIsNone(r["recommendation"])

    def test_bad_strategy(self):
        with self.assertRaises(ValueError):
            mod.simulate("bogus")


if __name__ == "__main__":
    unittest.main()
