import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from mimir_ingest_storage_guard import audit


def good():
    return {
        "ingesters": [
            {"instance_id": "ingester-0", "partition": 0},
            {"instance_id": "ingester-1", "partition": 1},
        ],
        "strong_read_wait_seconds": 20,
        "kafka_lag_alert_seconds": 10,
        "compactor_concurrency": 4,
        "compactor_saturation_alert": True,
        "store_gateway_bucket_index_sync_alert": True,
    }


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual([], audit(good()))

    def test_missing_suffix(self):
        c = good()
        c["ingesters"] = [{"instance_id": "ingester-a"}]
        self.assertTrue(any("suffix" in x for x in audit(c)))

    def test_duplicate_partition(self):
        c = good()
        c["ingesters"][1]["instance_id"] = "other-0"
        c["ingesters"][1]["partition"] = 0
        self.assertTrue(any("also claimed" in x for x in audit(c)))

    def test_declared_mismatch(self):
        c = good()
        c["ingesters"][0]["partition"] = 5
        self.assertTrue(any("declared partition 5" in x for x in audit(c)))

    def test_wait_budget(self):
        c = good()
        c["strong_read_wait_seconds"] = 30
        self.assertTrue(any("exceeds" in x for x in audit(c)))
        c = good()
        del c["strong_read_wait_seconds"]
        self.assertTrue(any("unvalidated" in x for x in audit(c)))

    def test_lag_alert_after_wait(self):
        c = good()
        c["kafka_lag_alert_seconds"] = 20
        self.assertTrue(any("no earlier" in x for x in audit(c)))
        c = good()
        del c["kafka_lag_alert_seconds"]
        self.assertTrue(any("unalerted" in x for x in audit(c)))

    def test_compactor(self):
        c = good()
        c["compactor_saturation_alert"] = False
        self.assertTrue(any("saturation" in x for x in audit(c)))
        c = good()
        c["compactor_concurrency"] = 0
        self.assertTrue(any("positive integer" in x for x in audit(c)))

    def test_store_gateway(self):
        c = good()
        c["store_gateway_bucket_index_sync_alert"] = False
        self.assertTrue(any("bucket-index" in x for x in audit(c)))
        self.assertTrue(audit({}))


if __name__ == "__main__":
    unittest.main()
