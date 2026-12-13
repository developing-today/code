"""Oracles for collection-scoped text projections and reciprocal rank fusion."""

from contextlib import contextmanager
import hashlib
import itertools
import sqlite3
import unittest
from unittest.mock import patch

import atlas_graph


def digest(text):
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def vectors():
    return {
        "model": "example@1",
        "query_sha256": digest("car"),
        "query": [4, 0],
        "documents": {
            digest("car"): [2, 2],
            digest("automobile"): [1, 0],
            digest("unrelated"): [-1, 0],
            digest("private"): [999, 0],
        },
    }


class GraphSearchTest(unittest.TestCase):
    def test_scoped_fusion(self):
        # Oracle: cosine orders automobile before car, independent of norm.
        # Only car has lexical evidence. Extra vectors never consume a rank.
        rows = [("b", "car"), ("a", "car"), ("c", "automobile"), ("d", "unrelated")]
        for permutation in itertools.permutations(rows):
            hits = atlas_graph.search(dict(permutation), "car", vectors=vectors())
            self.assertEqual([hit["id"] for hit in hits], ["a", "b", "c"])
            self.assertEqual(hits[0]["lexical_rank"], 1)
            self.assertEqual(hits[0]["vector_rank"], 2)
            self.assertAlmostEqual(hits[0]["score"], 1 / 61 + 1 / 62)
            self.assertIsNone(hits[2]["lexical_rank"])
            self.assertEqual(hits[2]["vector_rank"], 1)

    def test_lexical_only(self):
        # Oracle: count unique case-insensitive terms. No model or service needed.
        hits = atlas_graph.search({"a": "car", "b": "red Car"}, "car CAR red")
        self.assertEqual([row["id"] for row in hits], ["b", "a"])
        self.assertIsNone(hits[0]["vector_rank"])
        self.assertEqual(atlas_graph.search({"a": "car"}, "bus"), [])

    def test_unbounded_binary_and_object_ids_fail_closed(self):
        # Boundary (BE774): binary paths and object IDs are bounded,
        # NUL-free labels, like every sibling boundary in this package.
        with self.assertRaises(ValueError):
            atlas_graph.search({"a": "car"}, "car", binary="x" * 4097)
        for object_id in ("x" * 4097, "a\x00b"):
            with self.subTest(object_id=object_id[:8]):
                with self.assertRaises(ValueError):
                    atlas_graph.search({object_id: "car"}, "car")

    def test_exact_binding_and_limits(self):
        # Oracle: stale query, invalid dimension, NaN and zero norm must fail.
        for override in [
            {"model": " "}, {"query_sha256": digest("Car")}, {"query": [1] * 4097},
            {"query": [0, 0]}, {"query": [True, 0]}, {"query": [float("nan"), 0]},
            {"documents": {digest("car"): [1]}}, {"documents": {"id": [1, 0]}},
        ]:
            with self.assertRaises(ValueError):
                atlas_graph.search({"a": "car"}, "car", vectors=vectors() | override)
        # Changing a single byte removes the vector match.
        self.assertEqual(atlas_graph.search({"c": "automobile "}, "car", vectors=vectors()), [])
        for query in [" ", "z" * 4097, " ".join(map(str, range(33)))]:
            with self.assertRaises(ValueError):
                atlas_graph.search({}, query)
        # Oracle (#23409): documents shape is validated like every other
        # boundary — ValueError, never AttributeError or non-string hit IDs.
        for documents in [[("a", "car")], {"a": 123}, {1: "car"},
                          {None: "car"}, {"a": b"car"}]:
            with self.assertRaises(ValueError):
                atlas_graph.search(documents, "car")
        # Oracle (#23444): binary/embed are validated up front like every
        # other boundary — ValueError, never a TypeError leak from calling
        # a non-callable embed, and never silently ignored on empty input.
        for kwargs in [{"binary": 123}, {"binary": b"atlas"}, {"binary": ""},
                       {"binary": "a\0b"}, {"embed": 123}, {"embed": "x"}]:
            with self.assertRaises(ValueError):
                atlas_graph.search({"a": "car"}, "car", **kwargs)
            with self.assertRaises(ValueError):
                atlas_graph.search({}, "car", **kwargs)

    def test_surrogates_and_blank_identifiers_refused(self):
        # Oracle: unencodable or blank identifiers fail closed with
        # ValueError, never a UnicodeEncodeError leak or a blank hit ID.
        for documents, query, kwargs in [
            ({"a": "car"}, "ca\ud800r", {}),
            ({"a": "ca\ud800r"}, "car", {}),
            ({"": "car"}, "car", {}),
            ({"  ": "car"}, "car", {}),
            ({"a\ud800": "car"}, "car", {}),
            ({"a": "car"}, "car", {"binary": "  "}),
            ({}, "car", {"binary": "\ud800"}),
            ({"a": "car"}, "car",
             {"vectors": vectors() | {"model": "example\ud800"}}),
        ]:
            with self.assertRaises(ValueError):
                atlas_graph.search(documents, query, **kwargs)

    def test_real_atlas_notes_index(self):
        # Oracle: inspect the actual provider's SQLite projection. Fake only
        # the service process. Two identical texts must occupy one chunk.
        provider = atlas_graph._atlas_provider()
        replies = [digest("red car")]

        @contextmanager
        def service(binary, directory, documents):
            path = directory / "index.db"
            self.assertEqual(documents[0]["source"], {
                "source_id": "graph-text", "revision_id": digest("red car")
            })
            provider.index_documents(path, documents)
            db = sqlite3.connect(path)
            try:
                self.assertEqual(db.execute(
                    "SELECT sessions.id, chunks.content_hash FROM sessions "
                    "JOIN chunks ON sessions.id = chunks.message_id"
                ).fetchall(), [(digest("red car"), digest("red car"))])
            finally:
                db.close()

            class Client:
                def search(self, query):
                    return replies

            yield Client()

        docs = {"alice": "red car", "bob": "red car"}
        with patch.object(atlas_graph, "_atlas_provider", return_value=provider), \
                patch.object(provider, "running_atlas", service):
            hits = atlas_graph.search(docs, "red", binary="atlas-search")
            self.assertEqual([hit["id"] for hit in hits], ["alice", "bob"])
            replies.append(digest("hidden"))
            with self.assertRaises(ValueError):
                atlas_graph.search(docs, "red", binary="atlas-search")

    def test_object_id_bytes_count_toward_total_budget(self):
        # Boundary (lane 0936-R-BE775, #23627): the 32 MiB total budget
        # counts object-ID bytes, not only text; 8193 max-length IDs
        # with tiny text exceed it.
        documents = {f"{i:05d}" + "x" * 4091: "car" for i in range(8193)}
        with self.assertRaisesRegex(ValueError, "32 MiB total"):
            atlas_graph.search(documents, "car")


if __name__ == "__main__":
    unittest.main()
