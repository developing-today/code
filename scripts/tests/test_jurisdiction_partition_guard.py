import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from jurisdiction_partition_guard import check

good = {
    "jurisdiction": "us",
    "known_jurisdictions": ["us", "eu"],
    "world_jurisdiction": "us",
    "blob_jurisdiction": "us",
    "blob_key_jurisdiction_prefixed": True,
}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check(good), [])

    def test_missing(self):
        g = dict(good)
        del g["jurisdiction"]
        g["world_jurisdiction"] = None
        g["blob_jurisdiction"] = None
        self.assertTrue(check(g))

    def test_unknown(self):
        g = dict(
            good, jurisdiction="xx", world_jurisdiction="xx", blob_jurisdiction="xx"
        )
        self.assertTrue(check(g))

    def test_world_mismatch(self):
        g = dict(good, world_jurisdiction="eu")
        self.assertTrue(check(g))

    def test_blob_mismatch(self):
        g = dict(good, blob_jurisdiction="eu")
        self.assertTrue(check(g))

    def test_unprefixed(self):
        g = dict(good, blob_key_jurisdiction_prefixed=False)
        self.assertTrue(check(g))

    def test_cross(self):
        g = dict(good, cross_partition_access_allowed=True)
        self.assertTrue(check(g))

    def test_migration(self):
        g = dict(good, migration_without_repartition_check=True)
        self.assertTrue(check(g))


if __name__ == "__main__":
    unittest.main()
