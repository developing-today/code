import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from use_count_host_policy import (
    HostUseCounter,
    partition_verdict,
    validate_protocol_record,
)


class T(unittest.TestCase):
    def test_clean_record(self):
        self.assertEqual(validate_protocol_record({"id": "x"}), [])

    def test_bound_field_refused(self):
        self.assertTrue(validate_protocol_record({"max_uses": 3}))

    def test_remaining_refused(self):
        self.assertTrue(validate_protocol_record({"remaining_uses": 1}))

    def test_counter_exhausts(self):
        c = HostUseCounter(2)
        self.assertEqual([c.try_use(), c.try_use(), c.try_use()], [True, True, False])

    def test_remaining(self):
        c = HostUseCounter(3)
        c.try_use()
        self.assertEqual(c.remaining, 2)

    def test_bad_bound(self):
        with self.assertRaises(ValueError):
            HostUseCounter(-1)

    def test_partition_divergence_ok(self):
        a, b = HostUseCounter(1), HostUseCounter(1)
        a.try_use()
        b.try_use()
        v = partition_verdict([a, b])
        self.assertTrue(v["ok"])
        self.assertEqual(v["total_used"], 2)


if __name__ == "__main__":
    unittest.main()
