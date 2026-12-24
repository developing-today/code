import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from atlas_query_frontend import (QueryFrontendError, correct,
                                  damerau_levenshtein, merge_variants,
                                  query_class, rewrite_cache_key,
                                  trigram_jaccard)

VOCAB = {"the": 1000, "atlas": 500, "search": 400, "query": 300}

class T(unittest.TestCase):
    def test_transposition_is_one_edit(self):
        self.assertEqual(damerau_levenshtein("teh", "the"), 1)
        self.assertEqual(damerau_levenshtein("atlas", "atlas"), 0)
        self.assertGreater(trigram_jaccard("atlas", "atals"), 0.1)
        self.assertGreater(trigram_jaccard("teh", "the"), 0.1)
    def test_correction_keeps_raw_variant_first(self):
        v = correct("teh atlas serach", VOCAB)
        self.assertEqual(v[0], {"text": "teh atlas serach",
                                "kind": "raw"})
        self.assertEqual(v[1]["text"], "the atlas search")
    def test_conservative_no_candidate_no_change(self):
        v = correct("zxqw atlas", VOCAB)
        self.assertEqual(len(v), 1)
        self.assertEqual(correct("the atlas", VOCAB),
                         [{"text": "the atlas", "kind": "raw"}])
    def test_exclusions_gate_both_stages_off(self):
        self.assertEqual(query_class('"exact phrase"'), "exact")
        self.assertEqual(query_class("Traceback (most recent call)"),
                         "error-paste")
        self.assertEqual(query_class("scripts/atlas_query.py"), "code")
        v = correct('"teh atlas"', VOCAB)
        self.assertEqual(len(v), 1)
    def test_toggles(self):
        self.assertEqual(len(correct("teh atlas", VOCAB, "off")), 1)
        v = correct("teh atlas", VOCAB, "deprioritized")
        self.assertTrue(v[1]["deprioritized"])
        with self.assertRaises(QueryFrontendError):
            correct("teh atlas", VOCAB, "sometimes")
    def test_dual_submission_provenance_merge(self):
        merged = merge_variants(
            [{"id": "a", "score": 1}, {"id": "b", "score": 2}],
            [{"id": "b", "score": 5}, {"id": "c", "score": 3}])
        by_id = {m["id"]: m for m in merged}
        self.assertEqual(by_id["a"]["provenance"], "raw-only")
        self.assertEqual(by_id["b"]["provenance"], "both")
        self.assertEqual(by_id["b"]["score"], 5)
        self.assertEqual(by_id["c"]["provenance"], "rewritten-only")
    def test_rewrite_cache_key_is_pure_pair(self):
        self.assertEqual(rewrite_cache_key("q", "m1"),
                         rewrite_cache_key("q", "m1"))
        self.assertNotEqual(rewrite_cache_key("q", "m1"),
                            rewrite_cache_key("q", "m2"))
        with self.assertRaises(QueryFrontendError):
            rewrite_cache_key("", "m1")

if __name__ == "__main__":
    unittest.main()
