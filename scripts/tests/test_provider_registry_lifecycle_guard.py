import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from provider_registry_lifecycle_guard import Record, validate


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(validate([Record("a")]), [])

    def test_0_lifecycle_states(self):
        self.assertTrue(validate([Record("a", lifecycle_states=False)]))

    def test_1_signed_manifest(self):
        self.assertTrue(validate([Record("a", signed_manifest=False)]))

    def test_2_grant_bound(self):
        self.assertTrue(validate([Record("a", grant_bound=False)]))

    def test_3_tombstone_retained(self):
        self.assertTrue(validate([Record("a", tombstone_retained=False)]))

    def test_4_stale_marked(self):
        self.assertTrue(validate([Record("a", stale_marked=False)]))

    def test_5_supersede_named(self):
        self.assertTrue(validate([Record("a", supersede_named=False)]))

    def test_6_inventory_updated(self):
        self.assertTrue(validate([Record("a", inventory_updated=False)]))


if __name__ == "__main__":
    unittest.main()
