import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import reading_shelf_policy as rs


class ReadingShelfTest(unittest.TestCase):
    def setUp(self):
        self.s = rs.Shelf()
        self.s.add_citation("c1", {"exact": "passage"}, "src@r1",
                            "passage text", note="mine")
        self.s.add_to_collection("a", "c1")
        self.s.add_to_collection("b", "c1")

    def test_two_collections_remove_one_keeps_other(self):
        self.s.remove_collection("a")
        self.assertIn("c1", self.s.collections["b"])
        self.assertIn("c1", self.s.citations)

    def test_merge_tags_rewrites_carriers(self):
        self.s.tag("c1", "old")
        self.s.merge_tags("old", "new")
        self.assertEqual(self.s.tags["c1"], {"new"})

    def test_revocation_removes_excerpt_everywhere(self):
        self.s.revoke("c1")
        self.assertIsNone(self.s.read("c1")["excerpt"])
        self.assertNotIn("passage text", self.s.export_web_annotation())

    def test_export_round_trip(self):
        self.s.tag("c1", "keep")
        back = rs.Shelf.import_web_annotation(self.s.export_web_annotation())
        self.assertEqual(back.collections["b"], {"c1"})
        self.assertEqual(back.tags["c1"], {"keep"})
        self.assertEqual(back.read("c1")["note"], "mine")

    def test_export_bounded(self):
        with self.assertRaises(ValueError):
            self.s.export_web_annotation(max_bytes=10)

    def test_snapshot_restore_restart(self):
        back = rs.Shelf.restore(self.s.snapshot())
        self.assertIn("c1", back.collections["a"])
        self.assertEqual(back.read("c1")["source_revision"], "src@r1")

    def test_unknown_citation_refused(self):
        with self.assertRaises(KeyError):
            self.s.add_to_collection("a", "nope")


if __name__ == "__main__":
    unittest.main()
