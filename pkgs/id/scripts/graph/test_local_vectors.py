"""Local embedding oracles. No model, network or external service required."""
import contextlib
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import atlas_graph
from collection import Collection
import local_vectors


def sha(text):
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def direction(x):
    return [x] + [0] * 767


def response(command, request):
    return {"model": local_vectors.MODEL, "query_sha256": sha(request["query"]),
            "query": direction(1), "documents": {
                sha(doc): direction(-1 if doc == "stone" else 1) for doc in request["documents"]
            }}


class LocalEmbeddingTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.collection = Collection(self.root / "store")
        self.addCleanup(self.collection.close)
        self.db = self.collection.db

    def embed(self, texts, query):
        return local_vectors.generate(self.db, [], texts, query)

    def test_rank_aliases_cache_repair_and_isolation(self):
        # Oracle: a positive cosine hit with no shared tokens, two aliases and
        # a negative control. Only previously unseen text crosses the boundary.
        with patch("local_vectors._invoke", side_effect=response) as run:
            docs = {"a": "automobile", "b": "automobile", "c": "stone"}
            hits = atlas_graph.search(docs, "car", embed=self.embed)
            self.assertEqual([row["id"] for row in hits], ["a", "b"])
            self.assertTrue(all(row["lexical_rank"] is None for row in hits))
            self.assertCountEqual(run.call_args.args[1]["documents"], ["automobile", "stone"])
            self.assertEqual(atlas_graph.search(docs, "sedan", embed=self.embed), hits)
            self.assertEqual(run.call_args.args[1], {"query": "sedan", "documents": []})
            self.db.execute("UPDATE graph_vectors SET vector=x'00' WHERE text_sha256=?",
                            (sha("stone"),))
            self.db.commit()
            self.assertEqual(atlas_graph.search({"c": "stone"}, "sedan", embed=self.embed), [])
            self.assertEqual(run.call_args.args[1]["documents"], ["stone"])
            atlas_graph.search({"a": "automobile "}, "sedan", embed=self.embed)
            self.assertEqual(run.call_args.args[1]["documents"], ["automobile "])
            with contextlib.closing(Collection(self.root / "other")) as other:
                local_vectors.generate(other.db, [], {sha("stone"): "stone"}, "car")
                self.assertEqual(run.call_args.args[1]["documents"], ["stone"])
            cached = set(row[0] for row in self.db.execute("SELECT text_sha256 FROM graph_vectors"))
            self.assertEqual(cached, {sha("automobile"), sha("stone"), sha("automobile ")})

    def test_reject_unbound_or_partial_reply_before_writes(self):
        # Oracle: every failed batch leaves a fresh table empty.
        docs = {"a": "one", "b": "two"}
        valid = response([], {"documents": list(docs.values()), "query": "three"})
        for change in [
            {"model": "wrong"}, {"query_sha256": sha("four")}, {"query": [1]},
            {"documents": {}}, {"documents": {**valid["documents"], sha("other"): direction(1)}},
            {"documents": {**valid["documents"], sha("two"): direction(float("inf"))}},
        ]:
            with patch("local_vectors._invoke", return_value=valid | change), self.assertRaises(ValueError):
                atlas_graph.search(docs, "three", embed=self.embed)
            self.assertEqual(self.db.execute("SELECT count(*) FROM graph_vectors").fetchone(), (0,))
        with patch("local_vectors._invoke") as run, self.assertRaises(ValueError):
            atlas_graph.search({str(i): str(i) for i in range(1025)}, "three", embed=self.embed)
        run.assert_not_called()

    def test_reject_document_key_not_bound_to_text(self):
        # Cache-poisoning oracle: a vector cached under sha("other") must
        # never be served for "stone"; reject before invoking the helper.
        with patch("local_vectors._invoke") as run:
            for texts, query in (({sha("other"): "stone"}, "car"),
                                 ({sha("stone"): 123}, "car"),
                                 ({sha("stone"): "stone"}, 123)):
                with self.subTest(texts=texts, query=query), self.assertRaises(ValueError):
                    local_vectors.generate(self.db, [], texts, query)
            run.assert_not_called()

    def test_cli_search_and_sparql(self):
        # Oracle: a local helper receives JSON on stdin and the second process
        # uses only cache hits. No vectors or query terms appear in either pack.
        helper = self.root / "helper"
        helper.write_text("""#!/usr/bin/env python3
import hashlib, json, sys
data = json.load(sys.stdin)
assert sys.argv[1:] == [__file__ + '.model', __file__ + '.lib']
assert data['documents'] == (['automobile'] if data['query'] == 'car' else [])
def sha(text):
    return hashlib.sha256(text.encode()).hexdigest()
v = [1] + [0] * 767
print(json.dumps({'model': 'MODEL_NAME', 'query_sha256': sha(data['query']),
                  'query': v, 'documents': {sha(d): v for d in data['documents']}}))
""".replace("MODEL_NAME", local_vectors.MODEL))
        helper.chmod(0o700)
        cli = [sys.executable, str(Path(__file__).with_name("graph.py")),
               "--store", self.root / "store"]
        mode = ["--embed-local", helper, str(helper) + ".model", str(helper) + ".lib"]
        path = self.root / "file"
        path.write_text("automobile")
        key = self.collection.add(path, fmt="text")
        before, after = self.root / "before", self.root / "after"
        self.collection.pack(before, True)
        result = json.loads(subprocess.check_output(cli + ["search", "car", *mode]))
        self.assertEqual(result[0]["id"], key)
        args = ["query", "ASK { ?s id:vectorRank 1 }", "--search", "sedan", *mode]
        self.assertTrue(json.loads(subprocess.check_output(cli + args))["boolean"])
        self.collection.pack(after, True)
        self.assertEqual(before.read_bytes(), after.read_bytes())

    def test_malformed_db_or_query_refused_before_table_or_helper(self):
        # Oracle: ValueError, never AttributeError; no graph_vectors table
        # is created and the helper is never invoked.
        with patch("local_vectors._invoke") as run:
            for bad_db in [None, "db", 123, object()]:
                with self.assertRaises(ValueError):
                    local_vectors.generate(bad_db, [], {}, "car")
            for bad_query in ["", " ", "z" * 4097, None, 123, "q\ud800"]:
                with self.assertRaises(ValueError):
                    local_vectors.generate(self.db, [], {}, bad_query)
            run.assert_not_called()
        self.assertEqual(self.db.execute(
            "SELECT count(*) FROM sqlite_master WHERE name='graph_vectors'"
        ).fetchone(), (0,))

    def test_malformed_helper_command_is_refused_before_subprocess(self):
        for command in ([], (), None, "/bin/true", [123], [b"helper"], [""], ["helper", None],
                        ["/bin/true\ud800"], ["/bin/true\0x"]):
            with self.subTest(command=command), self.assertRaises(ValueError):
                local_vectors.generate(self.db, command, {}, "car")
        with self.assertRaises(RuntimeError):
            local_vectors.generate(self.db, ("/nonexistent-atlas-helper",), {}, "car")

    def test_oversized_batch_and_command_refused_before_hashing(self):
        # Oracle (#23641): count/length caps reject before any text is
        # hashed, the helper is invoked, or a table is created; the
        # helper command itself is count/length bounded.
        big = "a" * (local_vectors.MAX_TEXT_BYTES + 1)
        with patch("local_vectors._invoke") as run, \
                patch("local_vectors._sha") as hashed:
            for texts in ({str(i): str(i)
                           for i in range(local_vectors.MAX_TEXTS + 1)},
                          {sha("x"): big},
                          {sha("x"): "a" * (local_vectors.MAX_TEXT_BYTES // 2 + 1),
                           sha("y"): "b" * (local_vectors.MAX_TEXT_BYTES // 2 + 1)}):
                with self.assertRaisesRegex(ValueError, "1024 distinct texts"):
                    local_vectors.generate(self.db, [], texts, "car")
            run.assert_not_called()
            hashed.assert_not_called()
        self.assertEqual(self.db.execute(
            "SELECT count(*) FROM sqlite_master WHERE name='graph_vectors'"
        ).fetchone(), (0,))
        for command in (["/bin/true"] * (local_vectors.MAX_COMMAND_ARGS + 1),
                        ["/" + "a" * local_vectors.MAX_COMMAND_ARG]):
            with self.assertRaises(ValueError):
                local_vectors._invoke(command, {})

    def test_surrogate_inputs_refused_with_module_value_error(self):
        # #23562 oracle: exact ValueError (not leaked UnicodeEncodeError,
        # its subclass) with the module's own message, before table/helper.
        with patch("local_vectors._invoke") as run:
            with self.assertRaisesRegex(ValueError, "nonempty query"):
                local_vectors.generate(self.db, [], {}, "q\ud800")
            with self.assertRaisesRegex(ValueError, "SHA-256 of their text"):
                local_vectors.generate(self.db, [], {"x": "t\ud800"}, "car")
            run.assert_not_called()
        self.assertEqual(self.db.execute(
            "SELECT count(*) FROM sqlite_master WHERE name='graph_vectors'"
        ).fetchone(), (0,))
        with self.assertRaisesRegex(ValueError, "helper command arguments"):
            local_vectors._invoke(["/bin/true\ud800"], {})
