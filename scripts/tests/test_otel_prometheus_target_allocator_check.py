import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from otel_prometheus_target_allocator_check import check_deployment

TA = {"enabled": True, "allocation_strategy": "consistent-hashing"}


class TargetAllocatorCheckTest(unittest.TestCase):
    def test_single_replica_no_allocator_ok(self):
        self.assertTrue(check_deployment({"replicas": 1})["ok"])

    def test_multi_replica_without_allocator_flagged(self):
        self.assertFalse(check_deployment({"replicas": 3})["ok"])

    def test_multi_replica_with_allocator_ok(self):
        spec = {"replicas": 3, "target_allocator": TA, "receiver": {}}
        self.assertTrue(check_deployment(spec)["ok"])

    def test_shard_relabel_with_allocator_flagged(self):
        spec = {
            "replicas": 3,
            "target_allocator": TA,
            "receiver": {
                "config": {
                    "scrape_configs": [{"relabel_configs": [{"replacement": "$SHARD"}]}]
                }
            },
        }
        self.assertFalse(check_deployment(spec)["ok"])

    def test_unknown_strategy_flagged(self):
        spec = {
            "replicas": 2,
            "receiver": {},
            "target_allocator": {"enabled": True, "allocation_strategy": "random"},
        }
        self.assertFalse(check_deployment(spec)["ok"])

    def test_stateful_processor_needs_consistent_hash(self):
        spec = {
            "replicas": 3,
            "target_allocator": TA,
            "receiver": {},
            "processors": ["cumulativetodelta"],
        }
        self.assertFalse(check_deployment(spec)["ok"])
        spec["consistent_hash_gateway"] = True
        self.assertTrue(check_deployment(spec)["ok"])

    def test_stateless_processors_fine(self):
        spec = {
            "replicas": 3,
            "target_allocator": TA,
            "receiver": {},
            "processors": ["batch", "memorylimiter"],
        }
        self.assertTrue(check_deployment(spec)["ok"])

    def test_bad_replicas_refused(self):
        for bad in (0, -1, "3", True):
            self.assertFalse(check_deployment({"replicas": bad})["ok"], bad)


if __name__ == "__main__":
    unittest.main()
