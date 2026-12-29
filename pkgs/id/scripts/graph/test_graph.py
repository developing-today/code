"""Cross-device, query and wire-format oracles."""
import json
import os
from pathlib import Path
import random
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from collection import (Collection, cid, copy_exact, decode, encode,
                        exclusive_output, inventory, pack_magic)
from projection import add_hits, project, query, searchable


class PortableTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.path = self.root / "note"
        self.pack = self.root / "snapshot"
        self.data = b'{"text":"orchard","items":[null,"null"],"a/b":{"x":true}}'
        self.path.write_bytes(self.data)
        self.a = self.device("a", 4096)
        self.b = self.device("b", 0)

    def device(self, name, limit):
        device = Collection(self.root / name, limit)
        self.addCleanup(device.close)
        return device

    @unittest.skipUnless(os.name == "posix", "POSIX permissions")
    def test_private_by_default(self):
        # Oracle: even a permissive umask cannot expose a new store or export.
        old = os.umask(0)
        try:
            device = self.device("private", 1024)
            device.add(self.path)
            device.pack(self.pack, True)
        finally:
            os.umask(old)
        for path in (self.root / "private", device.bucket, self.pack):
            self.assertEqual(path.stat().st_mode & 0o077, 0)

    def test_identity_and_rdf(self):
        # Oracle: BLAKE3 known answer, same RDF independent of payload placement.
        self.assertEqual(cid(b""), "content/raw-blake3-256."
                         "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262")
        x = self.a.add(self.path, "first", ["two", "one", "two"], "json")
        y = self.a.add(self.path, "second", ["three"], "json")
        self.assertNotEqual(x, y)
        link = self.a.link(x, "reply", y, 'hello "there"\n')
        self.a.link(link, "about", x)
        self.a.pack(self.pack)
        self.assertNotIn(self.data, self.pack.read_bytes())
        self.b.unpack(self.pack)
        self.assertEqual(self.b.placement(cid(self.data)), "missing")
        self.assertEqual(set(project(self.a)), set(project(self.b)))
        self.assertFalse(query(project(self.b, expand=True), "ASK { ?s id:document ?d }"))
        self.assertTrue(query(project(self.b), """
            ASK { ?x rel:reply ?y . ?x id:content ?hash . ?y id:content ?hash .
                  ?a id:subject ?x ; id:object ?y ; id:note ?n . FILTER(?x != ?y) }
        """))
        self.b.add(self.path, expected=cid(self.data))
        self.b.unpack(self.pack)
        self.assertEqual(self.b.placement(cid(self.data)), "bucket")
        self.assertEqual(self.a.placement(cid(self.data)), "inline")
        expanded = project(self.b, expand=True)
        self.assertEqual(set(project(self.a, expand=True)), set(expanded))
        self.assertTrue(query(expanded, """
            ASK { ?s id:document/field:text/id:text "orchard" .
                  ?s id:document/field:items ?array .
                  ?array ?p ?first . ?first id:index 0 ; id:json "null" .
                  ?array ?q ?v . ?v id:index 1 ; id:text "null" }
        """))
        self.assertEqual(len(list(query(expanded, "SELECT ?s WHERE { ?s id:source ?v }"))), 3)
        with self.assertRaises(ValueError):
            query(expanded, "ASK { SERVICE <https://example.org/> { ?s ?p ?o } }")

    def test_argument_types_are_not_coerced(self):
        # Oracle: a string source is one locator, never per-character
        # provenance; truthy non-bools never mint packs unpack() rejects
        # or symmetric links the caller did not ask for.
        with self.assertRaises(ValueError):
            self.a.reference(cid(b"absent"), 6, "other", "https://example.org", "bytes")
        with self.assertRaises(ValueError):
            self.a.add(self.path, sources="peer:one")
        self.assertEqual(self.a.objects(), {})
        # Oracle (#23408): a rejected add publishes nothing — with inline=0
        # the bucket replace cannot roll back, so validation must precede it.
        for kwargs in ({"fmt": "bogus"}, {"name": "x" * 2000}):
            with self.assertRaises(ValueError):
                self.b.add(self.path, **kwargs)
            self.assertEqual(self.b.objects(), {})
            self.assertEqual(list(self.b.bucket.iterdir()), [])
            self.assertEqual(self.b.placement(cid(self.data)), "missing")
        x = self.a.add(self.path, "a", ("peer:one",))
        y = self.a.add(self.path, "b")
        with self.assertRaises(ValueError):
            self.a.pack(self.pack, full="false")
        self.assertFalse(self.pack.exists())
        with self.assertRaises(ValueError):
            self.a.link(x, "next", y, undirected="false")
        self.assertEqual(len(self.a.objects()), 2)
        # Oracle (#23425): bool/float sizes are not byte counts, and
        # non-int/non-path boundary arguments raise ValueError, never
        # TypeError or a silently coerced threshold.
        import io
        for inline in (True, 1.5, "4096", None):
            with self.assertRaises(ValueError):
                Collection(self.root / "bad-inline", inline)
        for root in (123, None, b"store", ""):
            with self.assertRaises(ValueError):
                Collection(root)
        for size in (True, 1.5, "3", None, -1):
            with self.assertRaises(ValueError):
                self.a.stage(io.BytesIO(b"abc"), size, self.root)
            with self.assertRaises(ValueError):
                copy_exact(io.BytesIO(b"abc"), None, size)
        with self.assertRaises(ValueError):
            self.a.stage(io.BytesIO(b"abc"), 3, 123)

    def test_collection_boundary_shapes_fail_closed(self):
        # Oracle (BE757): malformed path/endpoint/descriptor arguments raise
        # ValueError before I/O or SQL binding, never TypeError,
        # AttributeError or sqlite3.ProgrammingError.
        import io
        x = self.a.add(self.path, "a")
        y = self.a.add(self.path, "b")
        for bad in (123, None, b"file", ""):
            with self.assertRaises(ValueError):
                self.a.add(bad)
            with self.assertRaises(ValueError):
                self.a.unpack(bad)
            with self.assertRaises(ValueError):
                with exclusive_output(bad):
                    pass
        for subject, target in (([x], y), (x, {"id": y}), (123, y), (x, None)):
            with self.assertRaises(ValueError):
                self.a.link(subject, "next", target)
        for obj in (None, {}, {"hash": 123, "size": 1},
                    {"hash": cid(self.data), "size": "1"},
                    {"hash": cid(self.data), "size": True},
                    {"hash": cid(self.data), "size": -1}):
            with self.assertRaises(ValueError):
                self.a.write_content(obj, io.BytesIO())
            with self.assertRaises(ValueError):
                self.a.read(obj)
        for sizes in (None, [], {cid(self.data): "1"}, {cid(self.data): True},
                      {"bogus": 1}):
            with self.assertRaises(ValueError):
                self.a.check_sizes(sizes)
        for staged in (None, [], {"bogus": self.path},
                       {cid(self.data): 123}):
            with self.assertRaises(ValueError):
                self.a.publish(staged)
        self.assertEqual(len(self.a.objects()), 2)
    def test_load_and_pack_selection_boundaries(self):
        # Oracle (#23458/#23463): malformed load path/limit and a pack
        # selection given two ways fail closed with ValueError.
        import graph as graph_cli
        self.assertEqual(graph_cli.load(self.path, len(self.data))["text"], "orchard")
        self.assertEqual(graph_cli.load(str(self.path), 1 << 20)["a/b"], {"x": True})
        for limit in (True, 1.5, "10", None, -1):
            with self.assertRaises(ValueError):
                graph_cli.load(self.path, limit)
        for path in (123, None, b"note", ""):
            with self.assertRaises(ValueError):
                graph_cli.load(path, 10)
        # Boundary: surrogate/overlong paths and absurd limits fail
        # closed with plain ValueError, not UnicodeEncodeError/OSError.
        for path in ("\ud800", "x" * 4097):
            with self.assertRaises(ValueError) as caught:
                graph_cli.load(path, 10)
            self.assertIs(type(caught.exception), ValueError)
        # Boundary (#23659): filesystem-shape paths fail closed with
        # plain ValueError — a FIFO must return, not block on open —
        # and the 4096 cap counts UTF-8 bytes, not characters.
        fifo = self.root / "fifo"
        os.mkfifo(fifo)
        for path in (self.root / "missing", self.root, fifo,
                     self.path / "child", "é" * 4096):
            with self.subTest(path=str(path)[:40]), \
                    self.assertRaises(ValueError) as caught:
                graph_cli.load(path, 10)
            self.assertIs(type(caught.exception), ValueError)
        # A symlink to a regular file still loads.
        link = self.root / "note-link"
        link.symlink_to(self.path)
        self.assertEqual(graph_cli.load(link, len(self.data))["text"], "orchard")
        with self.assertRaises(ValueError):
            graph_cli.load(self.path, (1 << 30) + 1)
        with self.assertRaises(ValueError):
            graph_cli.load(self.path, len(self.data) - 1)
        item = self.a.add(self.path, "a")
        with self.assertRaises(ValueError):
            self.a.pack(self.pack, only=cid(self.data), requested=[cid(self.data)])
        self.assertFalse(self.pack.exists())
        self.assertEqual(self.a.pack(self.pack, only=cid(self.data)), 1)

    def test_projection_boundary_shapes_fail_closed(self):
        # Oracle (BE757): malformed collection / truthy expand / malformed
        # verifier raise ValueError before any projection work.
        for bad in (None, object()):
            with self.assertRaises(ValueError):
                project(bad)
            with self.assertRaises(ValueError):
                searchable(bad)
        for kwargs in ({"expand": "false"}, {"expand": 1},
                       {"verifier": 123}, {"verifier": ""}):
            with self.assertRaises(ValueError):
                project(self.a, **kwargs)
    def test_ranked_refuses_malformed_collection_and_arguments(self):
        # Oracle (#23500): ranked validates its collection, arguments
        # namespace, and embed_local triple before any file load.
        import types

        import graph as graph_cli

        def ns(**kw):
            args = dict(vectors=None, embed_local=None, atlas_binary=None)
            args.update(kw)
            return types.SimpleNamespace(**args)

        self.assertEqual(graph_cli.ranked(self.a, ns(), "orchard"), [])
        for collection, args in (
                (None, ns()), (object(), ns()), (self.a, None),
                (self.a, types.SimpleNamespace()),
                (self.a, ns(embed_local="x")), (self.a, ns(embed_local=[1, 2])),
                (self.a, ns(embed_local=["a", "", "c"])),
                (self.a, ns(embed_local=["a", "b", "c", "d"])),
                (self.a, ns(vectors="/nonexistent", embed_local=["a", "b", "c"]))):
            with self.assertRaises(ValueError):
                graph_cli.ranked(collection, args, "orchard")

    def test_hash_selection_and_content_dedup(self):
        # Oracle: one exact payload for both labels, no unrelated rows or dangling links.
        x = self.a.add(self.path, "a")
        y = self.a.add(self.path, "b")
        self.a.link(x, "next", y)
        self.a.reference(cid(b"absent"), 6, "other", [], "bytes")
        with self.assertRaises(ValueError):
            self.a.pack(self.pack, True)
        self.assertFalse(self.pack.exists())
        self.a.pack(self.pack, True, cid(self.data))
        self.assertEqual(self.pack.read_bytes().count(self.data), 1)
        self.b.unpack(self.pack)
        self.assertEqual(set(self.b.objects()), {x, y})
        self.assertEqual(self.b.read(self.b.objects()[x]), self.data)
        self.assertEqual(len(list(self.b.bucket.iterdir())), 1)
        # Existing pack (#23763): exclusive_output refuses with
        # ValueError since #23639, never a leaked FileExistsError.
        with self.assertRaises(ValueError):
            self.b.pack(self.pack)

    def test_corrupt_input_atomicity(self):
        # Oracle: a damaged stream never publishes any part of an import.
        self.a.add(self.path)
        self.path.write_bytes(b"second")
        self.a.add(self.path)
        self.a.pack(self.pack, True)
        original = self.pack.read_bytes()
        for damaged in (original[:-1], original + b"x", original.replace(b'"note"', b'"nope"'),
                        original[:-1] + bytes([original[-1] ^ 1])):
            self.pack.write_bytes(damaged)
            with self.assertRaises(ValueError):
                self.b.unpack(self.pack)
            self.assertEqual(self.b.objects(), {})
            self.assertEqual(list(self.b.bucket.iterdir()), [])
        with self.assertRaises(ValueError):
            decode(b'{"x":1,"x":2}')
        # Oracle: non-JSON constants and overflowing floats never decode to
        # non-finite values encode() would refuse; finite floats still work.
        for damaged in (b'{"x":NaN}', b'[Infinity]', b'[-Infinity]',
                        b'{"x":[1e999]}', b'-1e999'):
            with self.assertRaises(ValueError):
                decode(damaged)
        self.assertEqual(decode(b'{"x":1.5e3}'), {"x": 1500.0})
        # Oracle (BE761): malformed codec/inventory shapes fail closed with
        # ValueError, never AttributeError/TypeError from json/blake3/dict.
        for bad in ("{}", 123, None, ["x"]):
            with self.assertRaises(ValueError):
                decode(bad)
        for bad in ({1}, b"x", "\ud800", object()):
            with self.assertRaises(ValueError):
                encode(bad)
        for bad in ("x", 123, None):
            with self.assertRaises(ValueError):
                cid(bad)
        for bad in ([], None, "x", 123):
            with self.assertRaises(ValueError):
                inventory(bad)
            with self.assertRaises(ValueError):
                pack_magic(bad)
        with self.assertRaises(ValueError):
            pack_magic({"k": "not-a-descriptor"})
        self.assertEqual(inventory({}), {})

    def test_generated_roundtrips_and_damaged_cache(self):
        # Model: a map of descriptor -> original bytes across threshold boundaries.
        rng = random.Random(350)
        expected = {}
        for size in [0, 1, 4095, 4096, 4097, 65535, 65536, 65537] + [
            rng.randrange(10000) for _ in range(30)
        ]:
            data = rng.randbytes(size)
            self.path.write_bytes(data)
            expected[self.a.add(self.path)] = data
        self.a.pack(self.pack, True)
        self.b.unpack(self.pack)
        self.b.unpack(self.pack)
        self.assertEqual({k: self.b.read(v) for k, v in self.b.objects().items()}, expected)
        obj = next(o for o in self.b.objects().values() if o["size"])
        (self.b.bucket / obj["hash"].split(".")[-1]).write_bytes(b"bad")
        with self.assertRaises(ValueError):
            self.b.read(obj)

    def test_selective_repair(self):
        # Oracle: build a fresh device from references, reuse its cached file,
        # then request and repair a damaged bucket entry without fetching both.
        self.a.add(self.path)
        self.b.add(self.path)
        self.path.write_bytes(b"another")
        self.a.add(self.path)
        self.a.pack(self.pack)
        self.b.unpack(self.pack)
        missing = self.b.missing()
        self.assertEqual(missing, [cid(b"another")])
        delta = self.root / "delta"
        self.a.pack(delta, full=True, requested=missing)
        self.assertNotIn(self.data, delta.read_bytes())
        self.b.unpack(delta)
        self.assertFalse(self.b.missing())
        (self.b.bucket / missing[0].split(".")[-1]).write_bytes(b"bad")
        self.assertEqual(self.b.missing(), missing)
        self.b.unpack(delta)
        self.assertFalse(self.b.missing())
        with self.assertRaises(ValueError):
            self.a.pack(self.root / "wrong", full=True, requested=[cid(b"unknown")])

    def test_native_projection(self):
        # Oracle: content and envelope references remain distinct, even at equal digest.
        key = self.a.add(self.path, fmt="record")
        content = cid(self.data)
        row = [{"kind": "content", "id": content}, {"kind": "typed", "tag": 5, "hex": "ab"},
               {"kind": "envelope", "id": content}]
        result = {"schema": "id.graph-export/v1", "record": content, "triples": [row, row],
                  "graph": "a"*64, "key": "b"*64, "signer": "alice", "context": "test",
                  "source_record": None}
        with patch("projection.subprocess.run") as run:
            run.return_value.stdout = json.dumps(result).encode()
            view = project(self.a, verifier="id-graph-export")
            self.assertEqual(run.call_args.kwargs["input"], self.data)
            self.assertEqual(len(list(query(view, """
                SELECT ?a WHERE { ?a id:subject ?s ; id:object ?o . FILTER(?s != ?o) }
            """))), 2)
            self.assertFalse(query(view, "ASK { ?s id:sourceRecord ?r }"))
            result["source_record"] = cid(b"evidence")
            run.return_value.stdout = json.dumps(result).encode()
            self.assertTrue(query(project(self.a, verifier="id-graph-export"),
                                  "ASK { ?s id:sourceRecord ?r }"))
            result["record"] = key
            run.return_value.stdout = json.dumps(result).encode()
            with self.assertRaises(ValueError):
                project(self.a, verifier="id-graph-export")

    def test_two_device_commands(self):
        # Oracle: the documented repair handshake recovers the original file
        # using only the exported request and the selected payload pack.
        def run(device, *args):
            return subprocess.check_output([
                sys.executable, str(Path(__file__).with_name("graph.py")),
                "--store", str(self.root / device), "--inline", "0", *args,
            ])

        key = run("sender", "add", self.path, "--format", "json").decode().strip()
        run("sender", "pack", self.pack)
        run("receiver", "unpack", self.pack)
        wanted = self.root / "wanted.json"
        wanted.write_bytes(run("receiver", "missing"))
        self.assertEqual(json.loads(wanted.read_bytes()), [cid(self.data)])
        delta = self.root / "repair"
        run("sender", "pack", delta, "--requested", wanted, "--full")
        run("receiver", "unpack", delta)
        self.assertEqual(json.loads(run("receiver", "missing")), [])
        recovered = self.root / "recovered"
        run("receiver", "get", key, recovered)
        self.assertEqual(recovered.read_bytes(), self.data)

    def test_query_and_hits_argument_shapes(self):
        # Oracle (#23426): malformed sparql/hits raise ValueError and a
        # malformed later hit leaves no earlier ranks in the store.
        store = project(self.a)
        for sparql in (123, None, b"ASK { ?s ?p ?o }"):
            with self.assertRaises(ValueError):
                query(store, sparql)
        good = {"id": "x", "lexical_rank": 1, "vector_rank": None, "score": 0.5}
        bad_hits = ["x", 123, None, [None], [{"id": "x"}],
                    [good | {"id": 123}], [good | {"id": ""}],
                    [good | {"lexical_rank": True}],
                    [good | {"vector_rank": 0}],
                    [good | {"score": "0.5"}],
                    [good | {"score": float("nan")}],
                    [good | {"score": float("inf")}],
                    [good | {"extra": 1}],
                    [good, good | {"score": "bad"}]]
        for hits in bad_hits:
            with self.assertRaises(ValueError):
                add_hits(store, hits)
        self.assertFalse(query(store, "ASK { ?s id:lexicalRank ?r }"))
        add_hits(store, [good])
        self.assertTrue(query(store, "ASK { ?s id:lexicalRank 1 }"))

    def test_cli(self):
        # Oracle: exercise actual commands and parse SPARQL JSON and N-Triples.
        from pyoxigraph import RdfFormat, parse
        cmd = [sys.executable, str(Path(__file__).with_name("graph.py")),
               "--store", str(self.root / "cli")]

        def call(*args):
            return subprocess.check_output(cmd + list(args))

        self.assertNotEqual(subprocess.run(cmd + ["list", "--oops"], capture_output=True).returncode, 0)
        self.assertFalse((self.root / "cli").exists())
        note = {"format": "id.atlas-note.v1", "text": "orchard"}
        self.path.write_text(json.dumps(note))
        key = call("add", str(self.path), "--format", "json").decode().strip()
        self.assertEqual(json.loads(call("search", "orchard"))[0]["id"], key)
        self.assertEqual(searchable(self.device("cli", 1)), {key: "orchard"})
        self.assertTrue(json.loads(call("query", "ASK { ?s id:label ?l }"))["boolean"])
        self.assertTrue(list(parse(call("triples"), format=RdfFormat.N_TRIPLES)))
        ask = "ASK { ?s id:lexicalRank 1 ; id:content ?hash }"
        self.assertTrue(json.loads(call("query", ask, "--search", "orchard"))["boolean"])
        self.assertFalse(json.loads(call("query", ask))["boolean"])
        result = self.root / "saved"
        call("get", key, str(result))
        self.assertEqual(self.path.read_bytes(), result.read_bytes())


if __name__ == "__main__":
    unittest.main()
