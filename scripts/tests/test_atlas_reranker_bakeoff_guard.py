import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from atlas_reranker_bakeoff_guard import validate, _good


class AtlasRerankerBakeoffGuardTest(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(validate(_good()), [])

    def test_missing_arm_flagged(self):
        self.assertTrue(validate(dict(_good(), arms=_good()["arms"][:3])))

    def test_hosted_without_drew_flagged(self):
        self.assertTrue(
            validate(
                dict(
                    _good(),
                    arms=_good()["arms"] + [dict(_good()["arms"][0], name="cohere")],
                )
            )
        )

    def test_no_golden_set_flagged(self):
        self.assertTrue(validate(dict(_good(), golden_set=None)))

    def test_wrong_baseline_flagged(self):
        self.assertTrue(
            validate(
                dict(_good(), baseline=dict(_good()["baseline"], fusion="bm25-only"))
            )
        )

    def test_unscored_arm_flagged(self):
        self.assertTrue(
            validate(
                dict(
                    _good(),
                    arms=[
                        dict(a, mrr=None) if a["name"] == "jina-reranker" else a
                        for a in _good()["arms"]
                    ],
                )
            )
        )

    def test_colbert_cost_unnamed_flagged(self):
        self.assertTrue(
            validate(
                dict(
                    _good(),
                    arms=[
                        dict(a, index_cost_named=False)
                        if a["name"] == "colbert-late-interaction"
                        else a
                        for a in _good()["arms"]
                    ],
                )
            )
        )

    def test_winner_not_beating_baseline_flagged(self):
        self.assertTrue(
            validate(
                dict(
                    _good(),
                    winner="mxbai-rerank",
                    arms=[
                        dict(a, recall_at_10=0.70) if a["name"] == "mxbai-rerank" else a
                        for a in _good()["arms"]
                    ],
                )
            )
        )


if __name__ == "__main__":
    unittest.main()
