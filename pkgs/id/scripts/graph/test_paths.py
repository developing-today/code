"""Path semantics checked against ordered pairs and descriptor IDs in a tiny multigraph."""
from itertools import product
import tempfile
import unittest
from unittest.mock import patch

from collection import Collection, cid
from match_syntax import parse
from patterns import match


class PathTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.graph = Collection(tmp.name)
        self.addCleanup(self.graph.close)
        self.nodes = [self.graph.reference(cid(b"x"), 1, name, [], "text")
                      for name in "ABCDEFG"]

    def rows(self, statement):
        with patch.object(self.graph, "objects", side_effect=AssertionError("full projection")):
            return match(self.graph, parse(statement))

    def test_mixed_directions_against_scan(self):
        # Oracle: expand each stored fact into permitted ordered triples, then
        # form the Cartesian product and discard disconnected or reused edges.
        # A loop has just one orientation. Parallel facts have independent IDs.
        a, b, c = self.nodes[:3]
        facts = [(a, b, False), (a, b, False), (b, a, False), (c, a, False),
                 (b, c, True), (a, c, True), (b, b, False), (c, c, True)]
        arcs = {"-[{}]->": [], "<-[{}]-": [], "-[{}]-": [], "~[{}]~": []}
        for i, (u, v, shared) in enumerate(facts):
            edge = self.graph.link(u, "r", v, str(i), undirected=shared)
            both = {(u, edge, v), (v, edge, u)}
            arcs["-[{}]-"].extend(both)
            if shared:
                arcs["~[{}]~"].extend(both)
            else:
                arcs["-[{}]->"].append((u, edge, v))
                arcs["<-[{}]-"].append((v, edge, u))

        for size in (2, 3):
            variables = "aebfcgd"[:2 * size + 1]
            for directions in product(arcs, repeat=size):
                path = "(a)" + "".join(d.format(e) + f"({v})"
                                       for d, e, v in zip(directions, "efg", "bcd"))
                trails = []
                for steps in product(*(arcs[d] for d in directions)):
                    if len({e for _, e, _ in steps}) != size:
                        continue
                    if any(x[2] != y[0] for x, y in zip(steps, steps[1:])):
                        continue
                    trails.append((steps[0][0], *(item for step in steps for item in step[1:])))
                for focus in (None, b):
                    where = f" WHERE {variables[-1]}.id='{focus}'" if focus else ""
                    statement = f"MATCH {path}{where} RETURN {','.join(variables)} LIMIT 1000"
                    with self.subTest(statement=statement):
                        expected = [t for t in trails if focus is None or t[-1] == focus]
                        self.assertLess(len(expected), 1000)
                        actual = [tuple(row[v + ".id"] for v in variables)
                                  for row in self.rows(statement)]
                        self.assertCountEqual(actual, expected)

    def test_cycle_closure_and_distinct_parallel_facts(self):
        # Oracle: returning on the same link in reverse would double this count.
        a, b, c = self.nodes[:3]
        edges = [self.graph.link(a, "r", b, note) for note in ("first", "second")]
        self.graph.link(c, "r", b)
        query = f"MATCH (a)-[e:r]->(b)<-[f:r]-(a) WHERE a.id='{a}' RETURN e,f"
        self.assertCountEqual(self.rows(query), [
            {"e.id": edges[0], "f.id": edges[1]},
            {"e.id": edges[1], "f.id": edges[0]},
        ])
        # Equal projections are still two distinct paths.
        self.assertEqual(self.rows(query.replace("RETURN e,f", "RETURN b")),
                         [{"b.id": b}, {"b.id": b}])

    def test_six_hops_from_final_endpoint(self):
        # Oracle: a directed chain has exactly one six-edge path ending at G.
        for u, v in zip(self.nodes, self.nodes[1:]):
            self.graph.link(u, "next", v)
        path = "(a)" + "".join(f"-[e{i}:next]->({v})" for i, v in enumerate("bcdefg"))
        query = f"MATCH {path} WHERE g.id='{self.nodes[-1]}' RETURN a.label,d.label,g.label"
        self.assertEqual(self.rows(query), [{"a.label": "A", "d.label": "D", "g.label": "G"}])

    def test_link_as_endpoint(self):
        # Oracle: two claims cite the same file, but only the first has evidence.
        a, b, x = self.nodes[:3]
        e = self.graph.link(a, "cites", b, "first")
        self.graph.link(a, "cites", b, "second")
        s = self.graph.link(x, "supports", e)
        self.graph.link(x, "supports", b)
        self.graph.annotate(e, "score", 91)
        query = "MATCH (a)-[e:cites]->(b), (x)-[s:supports]->(e)"
        for where in ("", f" WHERE s.id='{s}'", f" WHERE x.id='{x}'", " WHERE e.score=91"):
            self.assertEqual(self.rows(query + where + " RETURN e,x"), [{"e.id": e, "x.id": x}])
        self.assertFalse(self.rows(query + " WHERE e.score='91' RETURN a"))
