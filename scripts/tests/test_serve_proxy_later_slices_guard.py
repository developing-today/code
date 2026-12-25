import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import serve_proxy_later_slices_guard as guard


class TestGuard(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(guard.validate(guard.GOOD), [])

    def test_rule_0_stream_mapping(self):
        record = dict(guard.GOOD)
        record["stream_mapping"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_1_priority_scheduling(self):
        record = dict(guard.GOOD)
        record["priority_scheduling"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_2_keepalive_typed_ping(self):
        record = dict(guard.GOOD)
        record["keepalive_typed_ping"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_3_resumption(self):
        record = dict(guard.GOOD)
        record["resumption"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_4_codec_legs_landed(self):
        record = dict(guard.GOOD)
        record["codec_legs_landed"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_5_inventory_updated(self):
        record = dict(guard.GOOD)
        record["inventory_updated"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_6_programme_epic(self):
        record = dict(guard.GOOD)
        record["programme_epic"] = 0
        self.assertTrue(guard.validate(record))

    def test_rule_7_broker_complete_claimed(self):
        record = dict(guard.GOOD)
        record["broker_complete_claimed"] = True
        self.assertTrue(guard.validate(record))


if __name__ == "__main__":
    unittest.main()
