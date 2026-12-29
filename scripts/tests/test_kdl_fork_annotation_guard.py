import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from kdl_fork_annotation_guard import check

good = {
    "fork_base": "kdl-org/kdl-rs",
    "version_pinned": "6.7.1",
    "kdl_versions": ["1.0", "2.0"],
    "format_preserving": True,
    "serde": True,
    "kql": True,
    "annotations": ["children", "property", "universal"],
    "annotation_roundtrip_lossless": True,
}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check(good), [])

    def test_base(self):
        g = dict(good, fork_base="other")
        self.assertTrue(check(g))

    def test_unpinned(self):
        g = dict(good, version_pinned=None)
        self.assertTrue(check(g))

    def test_single_version(self):
        g = dict(good, kdl_versions=["2.0"])
        self.assertTrue(check(g))

    def test_not_preserving(self):
        g = dict(good, format_preserving=False)
        self.assertTrue(check(g))

    def test_no_serde(self):
        g = dict(good, serde=False)
        self.assertTrue(check(g))

    def test_missing_annotation(self):
        g = dict(good, annotations=["children", "property"])
        self.assertTrue(check(g))

    def test_lossy(self):
        g = dict(good, annotation_roundtrip_lossless=False)
        self.assertTrue(check(g))


if __name__ == "__main__":
    unittest.main()
