import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from atlas_filter_manifest_guard import check


def good():
    return {
        "dimensions": [
            {"name": "source-app", "kind": "generic_list", "exact_semantics": True}
        ],
        "parity_fixtures_identical": True,
        "cache_key_fields": ["manifest_version", "content_hash"],
        "writer_same_transaction": True,
        "serve_validates_surface": True,
    }


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check(good()), [])

    def test_empty(self):
        self.assertTrue(check({}))

    def test_sensitivity_key(self):
        g = good()
        g["dimensions"][0]["sensitivity"] = "x"
        self.assertTrue(check(g))

    def test_store_key(self):
        g = good()
        g["dimensions"][0]["store"] = "x"
        self.assertTrue(check(g))

    def test_exact(self):
        g = good()
        g["dimensions"][0]["exact_semantics"] = False
        self.assertTrue(check(g))

    def test_parity(self):
        g = good()
        g["parity_fixtures_identical"] = False
        self.assertTrue(check(g))

    def test_cache_key(self):
        g = good()
        g["cache_key_fields"] = ["manifest_version"]
        self.assertTrue(check(g))

    def test_writer(self):
        g = good()
        g["writer_same_transaction"] = False
        self.assertTrue(check(g))


if __name__ == "__main__":
    unittest.main()
