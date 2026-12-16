"""Lossless exchange oracles, without requiring a running database."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import Mock, patch

from collection import Collection, cid
import cypher_export


def example(collection):
    """Public fixture for the embedded database replay check."""
    a, b = [collection.reference(cid(b"sample"), 6, name, [], "text") for name in ("A", "B")]
    first = collection.link(a, "cites", b, "One")
    collection.link(a, "cites", b, 'Two " \n \\ 🪶')
    shared = collection.link(b, "related", a, undirected=True)
    collection.link(first, "supports", shared)
    score = collection.annotate(first, "score", 95)
    collection.annotate(first, "score", "95")
    collection.annotate(score, "reviewed", True)


class CypherTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = Path(tmp.name) / "neo"
        self.graph = Collection(Path(tmp.name) / "store")
        self.addCleanup(self.graph.close)
        example(self.graph)

    def test_projection(self):
        # Oracle: all input descriptors survive, user text stays out of statements.
        self.assertEqual(cypher_export.export(self.graph, self.path), 9)
        rows = cypher_export.read_rows(self.path)
        objects = self.graph.objects()
        self.assertEqual(rows, [{"id": k, **v} for k, v in sorted(objects.items())])
        for name, query in cypher_export.STEPS.items():
            self.assertIn("$rows", query)
            self.assertEqual((self.path / name).read_text(), query)
            self.assertNotIn("🪶", query)
        # Oracle (#23650): no-overwrite refusal is the fail-closed
        # ValueError, never a leaked FileExistsError.
        with self.assertRaisesRegex(ValueError, "expected a new bundle directory"):
            cypher_export.export(self.graph, self.path)

    def test_read_before_session(self):
        # Oracle: no database activity for duplicate, dangling or altered rows.
        cypher_export.export(self.graph, self.path)
        rows = cypher_export.read_rows(self.path)
        session = Mock()
        for bad in [rows + rows[:1], [r for r in rows if r["kind"] != "file"],
                    [rows[0] | {"id": cid(b"bad")}], {}, [None]]:
            (self.path / "objects.json").write_text(json.dumps(bad))
            with self.assertRaises(ValueError):
                cypher_export.import_bundle(session, self.path)
            self.assertEqual(session.mock_calls, [])

    def test_fixed_statements_and_counts(self):
        # Oracle: statements from the bundle never run and incomplete writes raise.
        cypher_export.export(self.graph, self.path)
        (self.path / "shared.cypher").write_text("not the real statement")
        tx, session = Mock(), Mock()
        session.execute_write.side_effect = lambda callback: callback(tx)
        tx.run.return_value.single.side_effect = [{"applied": count}
                                                 for count in (9, 3, 1, 3, 9, 3, 0, 3)]
        self.assertEqual(cypher_export.import_bundle(session, self.path), 9)
        self.assertEqual([args.args[0] for args in tx.run.call_args_list],
                         list(cypher_export.STEPS.values()))
        with self.assertRaises(ValueError):
            cypher_export.import_bundle(session, self.path)

    def test_path_argument_types(self):
        # Oracle (#23427): non-path bundle arguments raise ValueError
        # before any filesystem or session activity.
        for bad in (123, None, b"bundle", "", "bad\0path"):
            with self.assertRaises(ValueError):
                cypher_export.export(self.graph, bad)
            with self.assertRaises(ValueError):
                cypher_export.read_rows(bad)
            session = Mock()
            with self.assertRaises(ValueError):
                cypher_export.import_bundle(session, bad)
            self.assertEqual(session.mock_calls, [])
        self.assertFalse(self.path.exists())

    def test_malformed_collection_and_session_fail_closed(self):
        # Oracle (BE757): malformed collection/session raise ValueError
        # before filesystem or database activity, never AttributeError.
        for bad in (None, object()):
            with self.assertRaises(ValueError):
                cypher_export.export(bad, self.path)
            with self.assertRaises(ValueError):
                cypher_export.import_bundle(bad, self.path)
        self.assertFalse(self.path.exists())

    def test_malformed_session_results_fail_closed(self):
        # Oracle (BE761): malformed adapter results raise ValueError, never
        # AttributeError/TypeError/KeyError, and a bool is not a count.
        cypher_export.export(self.graph, self.path)
        session = Mock()
        session.run.return_value = object()
        with self.assertRaises(ValueError):
            cypher_export.import_bundle(session, self.path)
        for record in (None, [], {}, {"applied": True}, {"applied": "9"},
                       {"applied": -1}, {"applied": 9, "extra": 1}):
            tx, session = Mock(), Mock()
            session.execute_write.side_effect = lambda callback: callback(tx)
            tx.run.return_value.single.return_value = record
            with self.assertRaises(ValueError):
                cypher_export.import_bundle(session, self.path)
        tx, session = Mock(), Mock()
        session.execute_write.side_effect = lambda callback: callback(tx)
        tx.run.return_value = object()
        with self.assertRaises(ValueError):
            cypher_export.import_bundle(session, self.path)

    def test_surrogate_bundle_path_fails_closed(self):
        # Boundary (#23540): a lone-surrogate path must raise the module
        # ValueError, never leak UnicodeEncodeError from mkdir/open.
        bad = "bad\ud800path"
        with self.assertRaisesRegex(ValueError, "expected a non-empty bundle path"):
            cypher_export.export(self.graph, bad)
        with self.assertRaisesRegex(ValueError, "expected a non-empty bundle path"):
            cypher_export.read_rows(bad)

    def test_misshapen_bundle_path_fails_closed(self):
        # Oracle (#23650): existing file, missing parent and
        # file-as-parent raise ValueError, never OSError subclasses,
        # and pre-existing content is untouched.
        blocker = self.path.parent / "blocker"
        blocker.write_bytes(b"leave alone")
        for bad in (blocker, self.path.parent / "missing" / "bundle",
                    blocker / "bundle"):
            with self.subTest(path=bad), self.assertRaisesRegex(
                    ValueError, "expected a new bundle directory"):
                cypher_export.export(self.graph, bad)
        self.assertEqual(blocker.read_bytes(), b"leave alone")
        self.assertFalse(self.path.exists())

    def test_bounded_private_output(self):
        with patch.object(cypher_export, "MAX_DATA", 80), self.assertRaises(ValueError):
            cypher_export.export(self.graph, self.path)
        self.assertFalse(self.path.exists())

    def test_overlong_bundle_path_fails_closed(self):
        # Boundary (lane 0936-R-BE775): an overlong bundle path raises
        # ValueError, never a raw OSError ENAMETOOLONG from mkdir/open.
        bad = "x" * 5000
        with self.assertRaisesRegex(ValueError, "expected a non-empty bundle path"):
            cypher_export.export(self.graph, bad)
        with self.assertRaisesRegex(ValueError, "expected a non-empty bundle path"):
            cypher_export.read_rows(bad)
