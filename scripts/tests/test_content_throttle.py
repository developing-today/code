import sys, unittest

sys.path.insert(0, "scripts")
from content_throttle import Entry, reserve, verify_outcome, breaker, gap_alert


class T(unittest.TestCase):
    def test_allow_within_budgets(self):
        self.assertEqual(reserve([], now=1000, lane="a")[0], "allow")

    def test_per_minute_cap(self):
        es = [Entry(1000 - i * 0.1, "a") for i in range(45)]
        self.assertEqual(
            reserve(es, now=1000, lane="b")[1], "account per-minute budget"
        )

    def test_reserve_held_for_priority(self):
        es = [Entry(1000 - i * 10, f"lane{i % 20}") for i in range(225)]
        self.assertEqual(reserve(es, now=1000, lane="new")[0], "wait")
        self.assertEqual(reserve(es, now=1000, lane="new", priority=True)[0], "allow")

    def test_per_lane_cap_and_spacing_and_inflight(self):
        es = [Entry(1000 - i * 60, "a") for i in range(50)]
        self.assertEqual(reserve(es, now=1000, lane="a")[1], "per-lane hourly budget")
        self.assertEqual(
            reserve([], now=1000, lane="a", last_post=999.5)[1], "minimum spacing"
        )
        self.assertEqual(
            reserve([], now=1000, lane="a", inflight=8)[1], "in-flight cap"
        )

    def test_bulk_window(self):
        es = [Entry(1000 - i * 60, f"l{i}", bulk=True) for i in range(20)]
        self.assertEqual(
            reserve(es, now=1000, lane="x", bulk=True)[1], "bulk window budget"
        )

    def test_verify_by_read(self):
        self.assertEqual(verify_outcome(""), "failed")
        self.assertEqual(verify_outcome("https://example.invalid/issues/1"), "created")
        self.assertEqual(verify_outcome("", nonce_found=True), "verified_existing")

    def test_breaker(self):
        self.assertEqual(breaker(1, retry_after=30), ("wait", 30.0))
        self.assertEqual(breaker(3), ("wait", 240.0))
        self.assertEqual(breaker(5), ("stop", 900.0))

    def test_gap_alert(self):
        self.assertTrue(gap_alert(queued_filing=True, last_creation=0, now=301))
        self.assertFalse(gap_alert(queued_filing=False, last_creation=0, now=9999))


if __name__ == "__main__":
    unittest.main()
