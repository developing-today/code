"""Join planning, global work budgets and cross-process search evidence oracles."""
from dataclasses import replace
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from collection import Collection, cid
from match_syntax import parse, Step
from patterns import explain, match
from projection import searchable


def hit(key, rank):
    return {"id": key, "lexical_rank": rank, "vector_rank": None, "score": 1 / (60 + rank)}


class RankedPaths(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.c = Collection(self.root / "store")
        self.addCleanup(self.c.close)
        self.a, self.b, self.cite, self.other = [
            self.c.reference(cid(b"note"), 4, name, [], "text")
            for name in ("orchard", "trail", "heron", "forest")]
        self.e = self.c.link(self.a, "on", self.b, "sighting")
        self.f = self.c.link(self.b, "near", self.cite)
        self.g = self.c.link(self.other, "on", self.b)
        self.p = self.c.annotate(self.e, "topic", "canopy")
        self.pattern = parse("MATCH (a)-[e:on]->(b)-[f:near]->(c) RETURN a.label,e,c.label")

    def cli(self, *args, ok=True):
        store = self.root / ("store" if ok else "bad")
        cmd = [sys.executable, str(Path(__file__).with_name("graph.py")),
               "--store", str(store), "match", *args]
        result = subprocess.run(cmd, capture_output=True, text=True, timeout=15)
        if ok:
            self.assertEqual(result.returncode, 0, result.stderr)
            return json.loads(result.stdout)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(result.stdout, "")
        self.assertFalse(store.exists())

    def test_search_order_aliases_and_limit(self):
        # Oracle: the first *matching* hit wins. Empty or incompatible hints
        # never become a full graph read, even when there are matching paths.
        hits = [hit(self.cite, 1), hit(self.other, 2), hit(self.a, 3)]
        rows = match(self.c, self.pattern, seed="a", hits=hits)
        self.assertEqual([r["a.label"] for r in rows], ["forest", "orchard"])
        self.assertEqual(rows[0]["@search"], {**hits[1], "variable": "a", "bound_id": self.other})
        self.assertEqual(match(self.c, replace(self.pattern, limit=1), seed="a", hits=hits), rows[:1])
        self.assertEqual(match(self.c, self.pattern, seed="a", hits=[]), [])
        fixed = replace(self.pattern, filters=[("e", "id", self.e)])
        self.assertEqual(match(self.c, fixed, seed="e", hits=[hit(self.g, 1)]), [])
        self.assertEqual(match(self.c, fixed, seed="e", hits=[hit(self.e, 1)])[0]["e.id"], self.e)
        self.assertNotIn("@search", match(self.c, fixed)[0])

    def test_plan_anchors_and_cutoffs(self):
        # Oracle: anchoring the last node changes traversal order. Neither join
        # needs an unbound link scan, or a search provider to explain the plan.
        query = "MATCH (a)-[e:on]->(b)-[f:near]->(c) RETURN a"
        args = [query, "--seed", "c", "--search", "heron", "--vectors", "does-not-exist"]
        plan = self.cli(*args, "--explain")
        self.assertEqual([s["edge"] for s in plan], ["f", "e"])
        self.assertEqual([s["bound"] for s in plan], [["c"], ["b"]])
        for step in plan:
            self.assertIn("graph_to", str(step["plans"]))
        edge = explain(self.c, self.pattern, seed="f")
        self.assertEqual(edge[0]["bound"], ["f"])
        self.assertIn("SEARCH", str(edge[0]["plans"]))
        # Only one satisfying path is requested. Reading all candidates fails
        # this budget, while stopping immediately after the first result fits.
        single = parse("MATCH (a)-[e:on]->(b) RETURN e LIMIT 1")
        with patch("patterns.MAX_VISITS", 1):
            self.assertEqual(len(match(self.c, single)), 1)
            with self.assertRaisesRegex(ValueError, "descriptor visits"):
                match(self.c, replace(single, limit=2))
        with patch("patterns.MAX_LOOKUPS", 1), self.assertRaisesRegex(ValueError, "lookups"):
            match(self.c, single, seed="a", hits=[hit(self.cite, 1), hit(self.other, 2)])
        with patch("patterns.MAX_OUTPUT", 110), self.assertRaisesRegex(ValueError, "output"):
            match(self.c, single, seed="a", hits=[hit(self.a, 1)])

    def test_direct_boundary(self):
        # Oracle: direct construction cannot bypass the grammar or force a
        # disconnected expansion. Malformed later hits fail before returning rows.
        p = parse("MATCH (a)-[e]->(b) RETURN e LIMIT 1")
        extra = Step("b", "x", "c", None, "out")
        for steps in [[], None, (None,), (extra,) * 6, (extra, extra),
                      (replace(extra, edge="a"),), (replace(extra, left="z"),),
                      (replace(extra, direction="sideways"),), (replace(extra, right=" b"),)]:
            with self.assertRaises(ValueError):
                match(self.c, replace(p, steps=steps))
        for arg in [dict(seed="z", hits=[]), dict(hits=[]), dict(seed="a"),
                    dict(seed="a", hits=[hit(self.a, 1), hit("unknown", 1)]),
                    dict(seed="a", hits=[hit(self.a, 1), hit(self.other, False)]),
                    dict(hits=[], seed="e", via_property=" ")]:
            with self.assertRaises(ValueError):
                match(self.c, p, **arg)
        query = "MATCH (a)-[e]->(b) RETURN e"
        for args in [["--seed", "a"], ["--search", "term", "--seed", "z"],
                     ["--vectors", "input"], ["--via-property", "topic"], ["--search", " "]]:
            self.cli(query, *args, ok=False)

    def test_ranked_property_and_semantic_only_cli(self):
        # Oracle: only the requested property key reaches search, a hit binds
        # its actual subject and carries the original assertion ID as evidence.
        self.c.annotate(self.g, "private", "canopy")
        other = self.c.annotate(self.g, "topic\0private", "canopy")
        with patch.object(self.c, "objects", side_effect=AssertionError("full collection")):
            self.assertEqual(searchable(self.c, property_key="topic"), {self.p: 'topic "canopy"'})
            self.assertEqual(list(searchable(self.c, property_key="topic\0private")), [other])
        query = "MATCH (a)-[e:on]->(b)-[f:near]->(c) RETURN e,a.label"
        args = ["--seed", "e", "--via-property", "topic"]
        result, = self.cli(query, "--search", "canopy", *args)
        self.assertEqual(result["e.id"], self.e)
        self.assertEqual(result["@search"]["id"], self.p)
        self.assertEqual(result["@search"]["bound_id"], self.e)
        self.assertEqual(self.cli(query, "--search", "absent", *args), [])
        self.assertEqual(self.cli(query, "--search", "orchard")[0]["a.label"], "orchard")
        self.assertEqual(self.cli(query, "--search", "sighting", "--seed", "e")[0]["e.id"], self.e)
        vectors = self.root / "vectors"
        sha = lambda text: hashlib.sha256(text.encode()).hexdigest()
        vectors.write_text(json.dumps({"model": "test@1", "query_sha256": sha("trees"),
                                       "query": [1, 0], "documents": {
                                           sha('topic "canopy"'): [1, 0]}}))
        row, = self.cli(query, "--search", "trees", "--vectors", str(vectors), *args)
        self.assertIsNone(row["@search"]["lexical_rank"])
        self.assertEqual(row["@search"]["vector_rank"], 1)
        self.assertEqual(row["@search"]["id"], self.p)
