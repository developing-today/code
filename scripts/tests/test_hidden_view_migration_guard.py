import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import hidden_view_migration_guard as g

GOOD = {
    "name": "hanabi",
    "migrated": True,
    "uses_commit": True,
    "uses_reveal": True,
    "legacy_commitment": False,
    "salt_bytes": 16,
    "salt_source": "host",
    "plaintext_in_projection": False,
    "per_viewer_projection": True,
}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(g.evaluate([GOOD]), [])

    def test_unmigrated_quiet(self):
        self.assertEqual(g.evaluate([{"name": "bridge", "migrated": False}]), [])

    def test_no_commit(self):
        self.assertTrue(
            any("commit" in f for f in g.evaluate([dict(GOOD, uses_commit=False)]))
        )

    def test_no_reveal(self):
        self.assertTrue(
            any("reveal" in f for f in g.evaluate([dict(GOOD, uses_reveal=False)]))
        )

    def test_legacy_remains(self):
        self.assertTrue(
            any("legacy" in f for f in g.evaluate([dict(GOOD, legacy_commitment=True)]))
        )

    def test_short_salt(self):
        self.assertTrue(
            any("salt under" in f for f in g.evaluate([dict(GOOD, salt_bytes=15)]))
        )

    def test_bad_salt_source(self):
        self.assertTrue(
            any(
                "salt source" in f
                for f in g.evaluate([dict(GOOD, salt_source="seeded-rng")])
            )
        )

    def test_plaintext_and_duplicate(self):
        fs = g.evaluate([dict(GOOD, plaintext_in_projection=True), GOOD])
        self.assertTrue(any("plaintext" in f for f in fs))
        self.assertTrue(any("duplicate" in f for f in fs))


if __name__ == "__main__":
    unittest.main()
