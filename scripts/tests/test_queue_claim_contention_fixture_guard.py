import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import queue_claim_contention_fixture_guard as guard


class TestGuard(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(guard.validate(guard.GOOD), [])

    def test_rule_0_fixture_disposable(self):
        record = dict(guard.GOOD)
        record["fixture_disposable"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_1_source_sha_pinned(self):
        record = dict(guard.GOOD)
        record["source_sha_pinned"] = ""
        self.assertTrue(guard.validate(record))

    def test_rule_2_concurrency_levels(self):
        record = dict(guard.GOOD)
        record["concurrency_levels"] = [1, 8]
        self.assertTrue(guard.validate(record))

    def test_rule_3_fixture_sizes(self):
        record = dict(guard.GOOD)
        record["fixture_sizes"] = 1
        self.assertTrue(guard.validate(record))

    def test_rule_4_wrong_grants(self):
        record = dict(guard.GOOD)
        record["wrong_grants"] = 1
        self.assertTrue(guard.validate(record))

    def test_rule_5_duplicate_grants(self):
        record = dict(guard.GOOD)
        record["duplicate_grants"] = 1
        self.assertTrue(guard.validate(record))

    def test_rule_6_managed_latency_separate(self):
        record = dict(guard.GOOD)
        record["managed_latency_separate"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_7_partial_census_not_total(self):
        record = dict(guard.GOOD)
        record["partial_census_not_total"] = False
        self.assertTrue(guard.validate(record))


if __name__ == "__main__":
    unittest.main()
