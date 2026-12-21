"""Property graph oracles for identity, replication, projection and indexed traversal."""
from contextlib import closing
import io
import json
from pathlib import Path
import random
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from collection import Collection, MAGIC, MAGIC_V2, cid, copy_exact, encode, inventory, validate
import exchange
from match_syntax import Pattern, parse
from patterns import candidates, match, show
from projection import project, query, searchable


class PropertyGraph(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.c = Collection(self.root / "one")
        self.addCleanup(self.c.close)
        path = self.root / "file"
        path.write_bytes(b"content")
        self.a, self.b = [self.c.add(path, name, fmt="text") for name in ("one", "two")]

    def test_identity_and_legacy(self):
        # Oracle: the old descriptor hashes exactly its v1 fields.
        a, b = self.a, self.b
        old = {"kind": "link", "from": a, "to": b, "relation": "knows", "note": ""}
        edge = self.c.link(a, "knows", b)
        self.assertEqual(edge, cid(encode(old)))
        self.c.pack(self.root / "v1")
        self.assertTrue((self.root / "v1").read_bytes().startswith(MAGIC))
        other = self.c.link(b, "knows", a)
        both = self.c.link(b, "knows", a, undirected=True)
        self.assertEqual(len({edge, other, both}), 3)
        self.assertEqual(both, self.c.link(a, "knows", b, undirected=True))
        nested = self.c.link(edge, "supports", both)
        self.assertEqual(show(self.c, nested)["to"], both)
        rating = self.c.annotate(edge, "weight", 7)
        self.assertEqual(rating, self.c.annotate(edge, "weight", 7))
        self.c.annotate(rating, "verified", False)
        self.assertIs(show(self.c, rating)["properties"][0]["value"], False)
        self.assertEqual(show(self.c, edge)["properties"][0]["id"], rating)
        self.assertEqual(self.c.objects()[edge], old)
        self.assertEqual(searchable(self.c)[rating], "weight 7")
        store = project(self.c)
        self.assertTrue(query(store, """ASK {
            ?left rel:knows ?right . ?right rel:knows ?left .
            ?e prop:weight 7 ; id:property ?claim . ?claim prop:verified false .
            ?e rel:supports ?both . ?both id:undirected true
        }"""))
        self.c.link(a, "neighbor", b, undirected=True)
        self.assertTrue(query(project(self.c), "ASK { ?a rel:neighbor ?b . ?b rel:neighbor ?a }"))

    def test_claim_types_and_protected_fields(self):
        # Oracle: boolean true, integer 1 and text "1" are distinct assertions.
        e = self.c.link(self.a, "tags", self.b)
        self.c.annotate(e, "id", "shadow")
        self.c.annotate(e, "note", "metadata")
        for value in (True, 1, "1", False, ""):
            self.c.annotate(e, "rating", value)
        self.c.annotate(self.a, "ok", True)
        self.c.annotate(self.b, "title", "Other")
        pattern = parse("MATCH (a)-[e:tags]->(b) WHERE e.rating = 1 AND a.ok = true "
                        "RETURN e.id, e.rating, e.`prop:id`, e.note, b.title, b.missing")
        row, = match(self.c, pattern)
        self.assertEqual(row["e.id"], e)
        self.assertEqual(row["e.prop:id"], "shadow")
        self.assertEqual(row["e.note"], "")
        self.assertEqual(row["b.title"], "Other")
        self.assertIsNone(row["b.missing"])
        self.assertCountEqual([encode(v) for v in row["e.rating"]],
                              [b"true", b"1", b'"1"', b"false", b'""'])
        self.assertFalse(match(self.c, parse("MATCH (a)-[e]->(b) WHERE a.ok = 1 RETURN a")))
        # Storage preserves control characters. MATCH identifiers reject them.
        self.c.annotate(e, "n\0ul", "v")
        self.assertIn("n\0ul", [p["key"] for p in show(self.c, e)["properties"]])
        with self.assertRaises(ValueError):
            parse("MATCH (a)-[e]->(b) WHERE e.`n\0ul`='v' RETURN e")
        for key in ("a/b", "p:q", "💡", "first name"):
            self.c.annotate(e, key, "v")
            self.assertTrue(match(self.c, parse(
                f"MATCH (a)-[e]->(b) WHERE e.`{key}`='v' RETURN e")))
        self.assertTrue(query(project(self.c), "ASK { ?e <urn:id:property:a%2Fb> 'v' }"))

    def test_wire_and_bucket(self):
        # Oracle: independent receivers reconstruct identical descriptors. Placement
        # cannot influence v2 manifest or full pack bytes.
        edge = self.c.link(self.a, "peer", self.b, undirected=True)
        claim = self.c.annotate(edge, "score", 2**53 - 1)
        self.c.link(claim, "based-on", self.a)
        pack = self.root / "full"
        self.c.pack(pack, True)
        raw = pack.read_bytes()
        self.assertTrue(raw.startswith(MAGIC_V2))
        wrong = self.root / "wrong"
        wrong.write_bytes(MAGIC + raw[len(MAGIC):])
        with closing(Collection(self.root / "two", 0)) as other:
            with self.assertRaises(ValueError):
                other.unpack(wrong)
            self.assertEqual(other.objects(), {})
            other.unpack(pack)
            other.pack(self.root / "repacked", True)
            self.assertEqual((self.root / "repacked").read_bytes(), raw)
        bucket = exchange.open_bucket(self.root / "bucket")
        pin = exchange.publish(self.c, bucket)
        self.c.pack(self.root / "refs")
        self.assertEqual(pin, cid((self.root / "refs").read_bytes()))
        with closing(Collection(self.root / "three")) as other:
            exchange.pull(other, bucket, pin)
            self.assertEqual(self.c.objects(), other.objects())
            self.assertEqual(other.missing(), [cid(b"content")])
            self.assertEqual(pin, exchange.publish(self.c, bucket, True))
            exchange.pull(other, bucket, pin, True)
            self.assertEqual(other.missing(), [])

    def test_validation(self):
        # Oracle: only canonical symmetric links and resolved typed properties.
        a, b = sorted((self.a, self.b))
        edge = dict(kind="link", to=a, relation="R", note="", undirected=True)
        for change in [{"from": b}, {"from": a, "undirected": False},
                       {"from": a, "undirected": 1}, {"from": a, "extra": True}]:
            with self.assertRaises(ValueError):
                validate(edge | change)
        for value in (None, 1.0, [], {}, -2**53, 2**53, "λ" * 2049):
            with self.assertRaises(ValueError):
                self.c.annotate(a, "k", value)
        prop = dict(kind="property", key="score", subject=a, value=3)
        with self.assertRaises(ValueError):
            inventory({validate(prop): prop})
        with self.assertRaises(ValueError):
            self.c.annotate(cid(b"ghost"), "score", 0)
        self.assertEqual(len(self.c.objects()), 2)

    def test_index_migration_and_plan(self):
        # Oracle: a legacy SQLite store can be queried without calling objects()
        # or loading the RDF view. Both directions must use an index search.
        root = self.root / "old"
        root.mkdir()
        old = self.c.link(self.a, "r", self.b)
        with closing(sqlite3.connect(root / "graph.sqlite3")) as db, db:
            db.execute("CREATE TABLE objects(id TEXT PRIMARY KEY,descriptor BLOB NOT NULL)")
            db.executemany("INSERT INTO objects VALUES (?,?)",
                           [(key, encode(obj)) for key, obj in self.c.objects().items()])
        with closing(Collection(root)) as migrated, patch.object(
            migrated, "objects", side_effect=AssertionError("full scan")
        ):
            question = parse(f"MATCH (a)-[e:r]-(b) WHERE a.id='{self.a}' RETURN e")
            self.assertEqual(match(migrated, question), [{"e.id": old}])
            for reverse, index in [(False, "graph_from"), (True, "graph_to")]:
                sql, params = candidates(question, reverse)
                plan = list(migrated.db.execute("EXPLAIN QUERY PLAN " + sql, params))
                self.assertTrue(any("SEARCH" in row[3] and index in row[3] for row in plan), plan)
            migrated.annotate(old, "grade", "A")
            self.assertEqual(show(migrated, old)["properties"][0]["value"], "A")

    def test_random_multigraph_against_scan(self):
        # Model: enumerate ordered endpoint tuples per fact. Reverse self-loops
        # once only. Keep parallel edges with distinct notes and nested endpoints.
        rng = random.Random(903)
        pool = [self.a, self.b]
        facts = []
        for i in range(180):
            x, y = rng.choices(pool, k=2)
            mode = rng.choice([False, True])
            edge = self.c.link(x, "r", y, str(i), undirected=mode)
            facts.append((x, y, edge, mode))
            if i % 12 == 0:
                pool.append(edge)
        for arrow, direction in [("-[e]->", "out"), ("<-[e]-", "in"),
                                 ("-[e]-", "either"), ("~[e]~", "undirected")]:
            for focus in [None] + pool:
                condition = f" WHERE a.id='{focus}'" if focus else ""
                p = parse(f"MATCH (a){arrow}(b){condition} RETURN a,e,b LIMIT 1000")
                expected = []
                for x, y, edge, mode in facts:
                    if direction == "undirected" and not mode:
                        continue
                    if direction in ("out", "in"):
                        if mode:
                            continue
                        pairs = [(x, y) if direction == "out" else (y, x)]
                    else:
                        pairs = {(x, y), (y, x)}
                    expected.extend((u, edge, v) for u, v in pairs if not focus or u == focus)
                actual = [(row["a.id"], row["e.id"], row["b.id"]) for row in match(self.c, p)]
                self.assertCountEqual(actual, expected)


    def test_direct_pattern_invariants_enforced(self):
        # #23344: Pattern is public; match() must refuse invariants parse()
        # would never produce, before any DB read.
        self.c.link(self.a, "knows", self.b)
        base = dict(left="a", edge="e", right="b", relation="knows",
                    direction="out", filters=[], returns=[("a", "id")], limit=10)
        self.assertEqual(len(match(self.c, Pattern(**base))), 1)
        bad = [
            {**base, "limit": 0}, {**base, "limit": -1},
            {**base, "limit": 1001}, {**base, "limit": True},
            {**base, "limit": 1.5}, {**base, "direction": "sideways"},
            {**base, "direction": ""}, {**base, "right": "a"},
            {**base, "edge": "a"}, {**base, "left": " "},
            {**base, "filters": [("a", "id", self.a)] * 17},
            {**base, "returns": [("a", f"f{i}") for i in range(33)]},
            {**base, "filters": [("z", "id", self.a)]},
            {**base, "returns": [("z", "id")]},
            {**base, "returns": [("a", "id"), ("a", "id")]},
            # #23407: relation/field/value shapes parse() never produces
            # must refuse with ValueError, not crash later with TypeError.
            {**base, "relation": 123}, {**base, "relation": " "},
            {**base, "relation": "r" * 129}, {**base, "left": ["a"]},
            {**base, "filters": "abc"}, {**base, "returns": "a.id"},
            {**base, "filters": [("a", 123, "x")]},
            {**base, "filters": [("a", "id", ["x"])]},
            {**base, "filters": [("a", "id", 1.5)]},
            {**base, "filters": [("a", "id", 2**53)]},
            {**base, "filters": [("a", "id", "x" * 4097)]},
            {**base, "filters": [("a", "id")]},
            {**base, "returns": [("a", 123)]},
            {**base, "returns": [("a", "f" * 129)]},
            {**base, "returns": [("a",)]},
            # #23564: surrogates refuse with ValueError, not a leaked
            # UnicodeEncodeError (its subclass) from byte-length checks.
            {**base, "left": "a\ud800"}, {**base, "relation": "r\ud800"},
            {**base, "filters": [("a", "f\ud800", "x")]},
            {**base, "filters": [("a", "id", "v\ud800")]},
            {**base, "returns": [("a", "f\ud800")]},
        ]
        for kwargs in bad:
            with self.subTest(kwargs=kwargs):
                with self.assertRaises(ValueError):
                    match(self.c, Pattern(**kwargs))
        # Malformed pattern/collection shapes fail closed with ValueError,
        # never AttributeError/KeyError; parse() never yields empty returns.
        with self.assertRaises(ValueError):
            match(self.c, Pattern(**{**base, "returns": []}))
        for bad_pattern in [None, "MATCH", 123, object()]:
            with self.assertRaises(ValueError):
                match(self.c, bad_pattern)
            with self.assertRaises(ValueError):
                candidates(bad_pattern, False)
        for bad_collection in [None, "store", 123, object()]:
            with self.assertRaises(ValueError):
                match(bad_collection, Pattern(**base))
            with self.assertRaises(ValueError):
                show(bad_collection, self.a)
        with self.assertRaises(ValueError):
            candidates(Pattern(**{**base, "filters": [("z", "id", self.a)]}), False)
        for bad_reverse in ["yes", 1, None]:
            with self.assertRaises(ValueError):
                candidates(Pattern(**base), bad_reverse)
        # Exact-message oracle: a leaked UnicodeEncodeError would not match.
        with self.assertRaisesRegex(ValueError, "three distinct variables"):
            match(self.c, Pattern(**{**base, "left": "a\ud800"}))
        with self.assertRaisesRegex(ValueError, "boolean, safe integer"):
            match(self.c, Pattern(**{**base, "filters": [("a", "id", "v\ud800")]}))

    def test_copy_exact_and_placement_boundaries(self):
        # Oracle: a stream returning more than requested, text blocks, or
        # non-streams fail closed; overshoot must not loop forever, and a
        # malformed placement key is a ValueError, not a sqlite leak.
        class Greedy:
            def read(self, size):
                return b"0123456789"
        class Text:
            def read(self, size):
                return "abcd"
        for src, dst in [(Greedy(), io.BytesIO()), (Text(), io.BytesIO()),
                         (None, io.BytesIO()), (io.BytesIO(b"abcd"), object())]:
            with self.assertRaises(ValueError):
                copy_exact(src, dst, 4)
        self.assertEqual(copy_exact(io.BytesIO(b"abcd"), io.BytesIO(), 4),
                         cid(b"abcd"))
        for key in [None, ["x"], "junk", 123]:
            with self.assertRaises(ValueError):
                self.c.placement(key)
        with tempfile.TemporaryDirectory() as tmp:
            for stream, expected in [(None, None), (io.BytesIO(b"x"), "junk")]:
                with self.assertRaises(ValueError):
                    self.c.stage(stream, 1, tmp, expected=expected)
            self.assertEqual(list(Path(tmp).iterdir()), [])

    def test_cli(self):
        # Oracle: no store creation for invalid syntax, then a full CLI read.
        cli = [sys.executable, Path(__file__).with_name("graph.py"), "--store"]
        bad = self.root / "absent"
        proc = subprocess.run(cli + [bad, "match", "MATCH (a) DELETE a"], capture_output=True)
        self.assertNotEqual(proc.returncode, 0)
        self.assertFalse(bad.exists())
        base = cli + [self.root / "one"]
        edge = subprocess.check_output(base + ["link", self.b, "r", self.a, "--undirected"],
                                       text=True).strip()
        key = subprocess.check_output(base + ["property", edge, "ok", "false"], text=True).strip()
        self.assertEqual(json.loads(subprocess.check_output(base + ["show", edge]))
                         ["properties"][0]["id"], key)
        result = subprocess.check_output(base + ["match",
            f"MATCH (x)~[r]~(y) WHERE x.id='{self.a}' AND r.ok=false RETURN y.label"])
        self.assertEqual(json.loads(result), [{"y.label": "two"}])
        subprocess.check_call(base + ["tigergraph", self.root / "bundle"], stdout=subprocess.PIPE)
        self.assertTrue((self.root / "bundle" / "objects.csv").is_file())
