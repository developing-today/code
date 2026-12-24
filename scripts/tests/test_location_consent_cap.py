import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from location_consent_cap import LocationGrant


class T(unittest.TestCase):
    def test_coarsened_to_ceiling(self):
        ok, fix = LocationGrant("a", "city", 1, 100).use("city", 123456, 654321, 1)
        self.assertTrue(ok)
        self.assertEqual(fix, ("city", 120000, 650000))

    def test_finer_than_ceiling_refused(self):
        self.assertFalse(LocationGrant("a", "city", 1, 100).use("precise", 0, 0, 1)[0])

    def test_coarser_request_still_ceiling(self):
        ok, fix = LocationGrant("a", "street", 1, 100).use("city", 12345, 12345, 1)
        self.assertTrue(ok)
        self.assertEqual(fix[0], "street")

    def test_per_use_exhaustion(self):
        g = LocationGrant("a", "city", 1, 100)
        g.use("city", 0, 0, 1)
        self.assertFalse(g.use("city", 0, 0, 2)[0])

    def test_expiry(self):
        self.assertFalse(LocationGrant("a", "city", 1, 100).use("city", 0, 0, 100)[0])

    def test_refusal_keeps_consent(self):
        g = LocationGrant("a", "city", 1, 100)
        g.use("precise", 0, 0, 1)
        self.assertTrue(g.use("city", 0, 0, 2)[0])

    def test_unknown_tier(self):
        self.assertFalse(LocationGrant("a", "city", 1, 100).use("gps", 0, 0, 1)[0])
        with self.assertRaises(ValueError):
            LocationGrant("a", "gps", 1, 100)

    def test_audit(self):
        g = LocationGrant("a", "city", 2, 100)
        g.use("city", 0, 0, 1)
        self.assertEqual(len(g.audit), 1)


if __name__ == "__main__":
    unittest.main()
