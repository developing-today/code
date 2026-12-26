import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from id_explorer_deploy_asset_fingerprint_guard import validate_assets


def good():
    return [
        {
            "path": "index.html",
            "content_hash": "c" * 64,
            "cache_control": "no-cache",
            "referenced_by_index": False,
        },
        {
            "path": "assets/app-abcdef01.js",
            "content_hash": "abcdef01" + "d" * 56,
            "cache_control": "public, max-age=31536000, immutable",
            "referenced_by_index": True,
        },
    ]


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate_assets(good()), [])

    def test_immutable_unhashed(self):
        a = good()
        a[1]["path"] = "assets/app.js"
        self.assertTrue(any("immutable without" in x for x in validate_assets(a)))

    def test_index_immutable(self):
        a = good()
        a[0]["cache_control"] = "immutable"
        self.assertTrue(any("index.html" in x for x in validate_assets(a)))

    def test_referenced_unfingerprinted(self):
        a = good()
        a[1]["path"] = "assets/app.js"
        a[1]["cache_control"] = "no-cache"
        self.assertTrue(any("not fingerprinted" in x for x in validate_assets(a)))

    def test_stale_hashed(self):
        a = good()
        a[1]["referenced_by_index"] = False
        self.assertTrue(any("stale" in x for x in validate_assets(a)))

    def test_duplicate(self):
        a = good()
        a.append(dict(a[1]))
        self.assertTrue(any("duplicate" in x for x in validate_assets(a)))

    def test_no_hash(self):
        a = good()
        a[0]["content_hash"] = ""
        self.assertTrue(any("without content_hash" in x for x in validate_assets(a)))

    def test_empty(self):
        self.assertTrue(any("no deploy" in x for x in validate_assets([])))


if __name__ == "__main__":
    unittest.main()
