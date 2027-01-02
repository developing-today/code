import sys, unittest
sys.path.insert(0, "src")
from id_search.explorer import Explorer

class TestExplorer(unittest.TestCase):
    def setUp(self):
        self.x = Explorer()
        self.x.add_content("f1", "auth.py", "h1", vector=[1.0, 0.0])
        self.x.add_content("f2", "login.py", "h2", vector=[0.9, 0.1])
        self.x.add_summary("f1", "s1", "old summary", vector=[0.0, 1.0], summarized_hash="h0")
        self.x.add_summary("f1", "s2", "new summary", vector=[1.0, 0.0], summarized_hash="h1")
        self.x.add_classification("f1", "c1", {"topic": "auth", "kind": "file"}, vector=[1.0, 0.0])

    def test_view_links_summary_classification_embed(self):
        v = self.x.view("f1")
        self.assertEqual(v["summary"]["text"], "new summary")
        self.assertFalse(v["summary"]["stale"])
        self.assertEqual(v["classification"]["labels"]["topic"], "auth")
        self.assertTrue(v["has_embed"])
        rels = {l["rel"] for l in v["links"]}
        self.assertIn("has_summary", rels); self.assertIn("classified_as", rels)

    def test_old_versions_tracked(self):
        vs = self.x.summary_versions("f1")
        self.assertEqual([v["text"] for v in vs], ["old summary", "new summary"])
        self.assertTrue(vs[0]["stale"])

    def test_best_stale_when_no_current(self):
        self.x.g.nodes["s2"].meta["current"] = False
        b = self.x.best_summary("f1")
        self.assertTrue(b["stale"])
        self.assertEqual(b["text"], "new summary")  # embed closest to content
        self.assertEqual(b["diff_from"], "h1")

    def test_follow_embed(self):
        hits = self.x.follow_embed("f1")
        self.assertIn("f2", [h["id"] for h in hits])

    def test_find_related_atlas_plus_graph(self):
        atlas = lambda vec, lim: [("f2", 0.9), ("atlas-only", 0.8)]
        rel = self.x.find_related("f1", atlas_fn=atlas)
        by_id = {r["id"]: r for r in rel}
        self.assertIn("atlas", by_id["f2"]["provenance"])
        self.assertIn("atlas-only", by_id)
        self.assertTrue(any("graph" in r["provenance"] for r in rel))

    def test_clearance_hides_private(self):
        self.x.add_content("secret1", "s", sensitivity="secret", vector=[1.0, 0.0])
        self.assertIsNone(self.x.view("secret1", clearance="public"))
        self.assertNotIn("secret1", [h["id"] for h in self.x.follow_embed("f1")])

if __name__ == "__main__":
    unittest.main()
