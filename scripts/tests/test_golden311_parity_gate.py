import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from golden311_parity_gate import evaluate, _good


class TestParity(unittest.TestCase):
    def test_gate_b_numbers_parity(self):
        self.assertEqual(evaluate(_good())["verdict"], "parity")

    def test_mrr_within_tolerance_parity(self):
        self.assertEqual(evaluate(_good(delta_mrr=0.003))["verdict"], "parity")

    def test_rewrite_running_waits(self):
        self.assertEqual(evaluate(_good(index_rewrite_running=True))["verdict"], "wait")

    def test_wrong_fingerprint_rejected(self):
        self.assertEqual(evaluate(_good(corpus_chunks=101000))["verdict"], "rejected")

    def test_wrong_query_count_rejected(self):
        self.assertEqual(evaluate(_good(queries=300))["verdict"], "rejected")

    def test_wrong_home_rejected(self):
        self.assertEqual(evaluate(_good(ran_from="~/atlas"))["verdict"], "rejected")

    def test_mismatch_needs_analysis(self):
        v = evaluate(_good(delta_hits=-3))
        self.assertEqual(v["verdict"], "mismatch")
        self.assertIn("analysis required", v["reasons"][0])

    def test_empty_rejected(self):
        self.assertEqual(evaluate({})["verdict"], "rejected")


if __name__ == "__main__":
    unittest.main()
