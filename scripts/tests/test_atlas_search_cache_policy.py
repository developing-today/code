import importlib.util, sys, unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "atlas_search_cache_policy.py"
spec = importlib.util.spec_from_file_location("atlas_search_cache_policy", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class T(unittest.TestCase):
    def dec(self, **kw):
        d = dict(cached_corpus="a", current_corpus="a", corpus_changed_at=100, now=150)
        d.update(kw)
        return mod.cache_decision(**d)

    def test_serve_until_corpus_changes(self):
        self.assertEqual(self.dec(), "serve")

    def test_staleness_window(self):
        self.assertEqual(self.dec(current_corpus="b"), "serve-stale")
        self.assertEqual(self.dec(current_corpus="b", now=1000), "recompute")

    def test_realtime_and_no_cache(self):
        self.assertEqual(self.dec(realtime=True), "recompute")
        self.assertEqual(self.dec(no_cache=True), "recompute")

    def test_clock_skew_recomputes(self):
        self.assertEqual(self.dec(current_corpus="b", now=50), "recompute")

    def test_flag_contract(self):
        self.assertEqual(
            mod.flag_contract({"spell", "planner"}, {"spell"}, {"planner"}), []
        )
        self.assertEqual(len(mod.flag_contract({"spell"}, set(), set())), 1)
        self.assertEqual(len(mod.flag_contract({"spell"}, {"spell"}, {"spell"})), 1)

    def test_fanout_bounded(self):
        self.assertEqual(mod.fanout_plan(29)["waves"], 1)
        p = mod.fanout_plan(2500)
        self.assertEqual(p["waves"], 3)
        self.assertTrue(p["chained"])
        with self.assertRaises(ValueError):
            mod.fanout_plan(0)

    def test_shard_winner_recall_gate(self):
        inc = {"recall10": 0.9, "p95_ms": 100}
        self.assertIs(mod.shard_winner({"recall10": 0.8, "p95_ms": 10}, inc), inc)
        cand = {"recall10": 0.9, "p95_ms": 50}
        self.assertIs(mod.shard_winner(cand, inc), cand)

    def test_unmeasured_never_wins(self):
        self.assertIsNone(
            mod.shard_winner(
                {"recall10": None, "p95_ms": 1}, {"recall10": 0.9, "p95_ms": 9}
            )
        )


if __name__ == "__main__":
    unittest.main()
