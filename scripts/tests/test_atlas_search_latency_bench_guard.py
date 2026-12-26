import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from atlas_search_latency_bench_guard import validate, _good


class AtlasSearchLatencyBenchGuardTest(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(validate(_good()), [])

    def test_wrong_golden_set_flagged(self):
        self.assertTrue(validate(dict(_good(), golden_set="golden-40")))

    def test_no_corpus_digest_flagged(self):
        self.assertTrue(validate(dict(_good(), corpus_digest=None)))

    def test_missing_shard_count_flagged(self):
        self.assertTrue(
            validate(
                dict(
                    _good(), arms=[a for a in _good()["arms"] if a.get("shards") != 64]
                )
            )
        )

    def test_d1_method_unnamed_flagged(self):
        self.assertTrue(
            validate(
                dict(
                    _good(),
                    arms=[
                        dict(a, vector_method=None) if a["kind"] == "d1" else a
                        for a in _good()["arms"]
                    ],
                )
            )
        )

    def test_raw_samples_missing_flagged(self):
        self.assertTrue(
            validate(
                dict(
                    _good(),
                    arms=[
                        dict(a, raw_samples_shipped=False)
                        if a["kind"] == "monolith"
                        else a
                        for a in _good()["arms"]
                    ],
                )
            )
        )

    def test_cloud_without_cap_flagged(self):
        self.assertTrue(
            validate(
                dict(
                    _good(),
                    arms=[
                        dict(a, cost_cap=None) if a["kind"] == "d1" else a
                        for a in _good()["arms"]
                    ],
                )
            )
        )

    def test_chosen_not_lowest_p95_flagged(self):
        self.assertTrue(validate(dict(_good(), chosen="fanout-16")))


if __name__ == "__main__":
    unittest.main()
