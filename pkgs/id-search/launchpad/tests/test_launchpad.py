import json, sys, tempfile, unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "python"))
from launchpad import (
    LocalIndex,
    merge_results,
    summarize_graph,
    write_atlas_files,
    validate_record,
)

DATA = json.loads((ROOT / "data/sample.json").read_text())
NOW = 1767225600000 + 864e5


class IndexTest(unittest.TestCase):
    def setUp(self):
        self.ix = LocalIndex()
        self.ix.add_all(DATA["docs"])

    def test_prefix_and_sources(self):
        rows = self.ix.search("atl", now_ms=NOW, seed_ids=["app:atlas"])
        self.assertTrue(rows)
        self.assertEqual(rows[0]["provenance"], "local")
        self.assertIn("catalog", {r["source"] for r in rows})

    def test_and_semantics(self):
        ids = [r["id"] for r in self.ix.search("atlas notes", now_ms=NOW)]
        self.assertEqual(ids, ["app:atlas-notes"])

    def test_history_boost_and_parts(self):
        rows = {r["id"]: r for r in self.ix.search("atlas", now_ms=NOW)}
        self.assertIn("parts", rows["hist:1"])
        self.assertGreater(rows["hist:1"]["parts"]["recency"], 0)

    def test_merge_server_wins(self):
        local = self.ix.search("atlas", now_ms=NOW)
        merged = merge_results(local, [{**local[0], "score": 0}])
        self.assertEqual(merged[0]["provenance"], "server")
        self.assertGreaterEqual(merged[0]["score"], local[0]["score"])

    def test_empty(self):
        self.assertEqual(self.ix.search("  "), [])


class SummarizeTest(unittest.TestCase):
    def test_records_and_files(self):
        recs = summarize_graph(DATA["graph"], query="MATCH (n) RETURN n")
        self.assertEqual(len(recs), 3)
        for r in recs:
            validate_record(r)
            self.assertTrue(r["official_desc"].startswith("Official:"))
            self.assertIn("text", r["link_summary"])
        atlas = [r for r in recs if r["id"] == "app:atlas"][0]
        self.assertEqual(atlas["link_summary"]["inbound_count"], 2)
        with tempfile.TemporaryDirectory() as d:
            m = write_atlas_files(recs, d)
            self.assertEqual(m["count"], 3)
            self.assertTrue((Path(d) / "atlas.jsonl").exists())
            md = (Path(d) / "app_atlas.md").read_text()
            for needle in (
                "app:atlas",
                "Atlas Search",
                "Official:",
                "Link summary",
                "Details",
            ):
                self.assertIn(needle, md)
            # determinism: rewrite -> identical manifest
            self.assertEqual(write_atlas_files(recs, d), m)


if __name__ == "__main__":
    unittest.main()
