"""Export oracles compare the CSV to the input descriptors and typed incidence graph."""

import csv
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

from collection import cid, encode
import tigergraph


class TigerGraphTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = Path(tmp.name) / "bundle"
        self.objects = {}
        self.collection = Mock(spec=["objects"])
        self.collection.objects.return_value = self.objects

    def add(self, **obj):
        uid = cid(encode(obj))
        self.objects[uid] = obj
        return uid

    def test_overlong_bundle_path_fails_closed(self):
        # Boundary (BE774): an overlong path is a plain ValueError before
        # any collection or filesystem work, never OSError ENAMETOOLONG.
        with self.assertRaises(ValueError):
            tigergraph.export(self.collection, "x" * 4097)
        self.collection.objects.assert_not_called()

    def test_typed_round_trip_and_incidence(self):
        # Oracle: canonical bytes recover each typed object, while fixed column
        # positions alone recover the two incidences of every directed link.
        tricky = 'x,"\n\r\\\x00←猫😀; DROP ALL'
        a, b = sorted(self.add(kind="file", label=name, size=3, hash=cid(b"abc"),
                               sources=[tricky], format="text") for name in [tricky, "other"])
        links = [self.add(kind="link", relation="cites", note=note,
                          **{"from": a, "to": b}) for note in ["", tricky]]
        nested = self.add(kind="link", relation=tricky, note="",
                          **{"from": links[0], "to": links[1]})
        shared = self.add(kind="link", relation="same", note="", undirected=True,
                          **{"from": a, "to": b})
        loop = self.add(kind="link", relation="same", note="", undirected=True,
                        **{"from": nested, "to": nested})
        expected = {}
        subject = loop
        for value in [True, 1, "1", "", tricky]:
            claim = self.add(kind="property", key=tricky, subject=subject, value=value)
            expected[claim] = subject
            subject = claim

        self.assertEqual(tigergraph.export(self.collection, self.path), len(self.objects))
        data = (self.path / "objects.csv").read_text(encoding="ascii")
        rows = list(csv.reader(data.splitlines()))
        self.assertEqual([row[0] for row in rows], sorted(self.objects))
        self.assertNotIn("DROP ALL", data)
        directed, symmetric, annotations = {}, {}, {}
        for uid, kind, mode, content, name, value, descriptor, first, second in rows:
            raw = bytes.fromhex(descriptor)
            self.assertEqual(cid(raw), uid)
            obj = self.objects[uid]
            self.assertEqual(json.loads(raw), obj)
            self.assertEqual(kind, obj["kind"])
            field = {"file": "label", "link": "relation", "property": "key"}[kind]
            self.assertEqual(bytes.fromhex(name).decode(), obj[field])
            self.assertEqual(content, obj.get("hash", "none"))
            if mode == "directed":
                directed[uid] = (first, second)
            elif mode == "symmetric":
                symmetric[uid] = {first, second}
            elif kind == "property":
                annotations[uid] = first
                restored = json.loads(bytes.fromhex(value))
                self.assertIs(type(restored), type(obj["value"]))
                self.assertEqual(restored, obj["value"])
        self.assertEqual(directed, {links[0]: (a, b), links[1]: (a, b), nested: tuple(links)})
        self.assertEqual(symmetric, {shared: {a, b}, loop: {nested}})
        self.assertEqual(annotations, expected)
        schema = (self.path / "schema.gsql").read_text()
        self.assertIn('TO EDGE IdTail VALUES ($7, $0) WHERE $2 == "directed"', schema)
        self.assertIn('TO EDGE IdHead VALUES ($0, $8) WHERE $2 == "directed"', schema)
        self.assertIn("TO EDGE IdHasProperty VALUES ($7, $0)", schema)
        self.assertIn('WHERE $2 == "symmetric" AND $7 != $8', schema)
        self.assertNotIn("DROP ALL", schema + (self.path / "queries.gsql").read_text())

    def test_invalid_or_over_budget_does_not_leave_a_bundle(self):
        # Oracle: no output directory on invalid references, invalid IDs, or overflow.
        self.add(kind="property", subject=cid(b"absent"), key="rank", value=1)
        with self.assertRaises(ValueError):
            tigergraph.export(self.collection, self.path)
        self.assertFalse(self.path.exists())
        self.objects.clear()
        key = self.add(kind="file", label="file", hash=cid(b"x"), format="bytes",
                       size=1, sources=[])
        with patch.object(tigergraph, "MAX_CSV", 8), self.assertRaises(ValueError):
            tigergraph.export(self.collection, self.path)
        self.assertFalse(self.path.exists())
        self.objects[key]["label"] = "changed"
        with self.assertRaises(ValueError):
            tigergraph.export(self.collection, self.path)
        self.assertFalse(self.path.exists())

    def test_path_argument_types(self):
        # Oracle (#23427): non-path bundle arguments raise ValueError
        # and leave no output directory behind.
        for bad in (123, None, b"bundle", "", "bad\0path"):
            with self.assertRaises(ValueError):
                tigergraph.export(self.collection, bad)
        self.assertFalse(self.path.exists())

    def test_malformed_collection_fails_closed(self):
        # Oracle (BE757): a malformed collection raises ValueError and
        # leaves no bundle behind, never AttributeError.
        for bad in (None, object()):
            with self.assertRaises(ValueError):
                tigergraph.export(bad, self.path)
        self.assertFalse(self.path.exists())

    def test_malformed_objects_and_surrogate_path_fail_closed(self):
        # Oracle (#23537): a non-dict objects() result and a surrogate
        # bundle path raise ValueError, never AttributeError or
        # UnicodeEncodeError, and leave no bundle behind.
        for bad in ([], "x", None, 42):
            self.collection.objects.return_value = bad
            with self.assertRaises(ValueError):
                tigergraph.export(self.collection, self.path)
            self.assertFalse(self.path.exists())
        self.collection.objects.return_value = {}
        with self.assertRaises(ValueError):
            tigergraph.export(self.collection, "bad\ud800path")
        self.assertFalse(self.path.exists())

    def test_no_overwrite(self):
        # Oracle (#23650): even a valid empty collection cannot replace
        # existing output, and refusal is the fail-closed ValueError,
        # never a leaked FileExistsError.
        self.assertEqual(tigergraph.export(self.collection, self.path), 0)
        sentinel = self.path / "objects.csv"
        sentinel.write_bytes(b"leave alone")
        with self.assertRaisesRegex(ValueError, "expected a new bundle directory"):
            tigergraph.export(self.collection, self.path)
        self.assertEqual(sentinel.read_bytes(), b"leave alone")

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
                tigergraph.export(self.collection, bad)
        self.assertEqual(blocker.read_bytes(), b"leave alone")
        self.assertFalse(self.path.exists())

