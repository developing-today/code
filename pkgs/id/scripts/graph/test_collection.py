"""Boundary oracles for collection descriptor validation (#23557)."""
import io
import os
from pathlib import Path
import tempfile
import unittest

from collection import (
    MAX_PAYLOAD, Collection, _require_path, _sources, copy_exact, decode,
    encode, label, validate,
)

SUBJECT = "content/raw-blake3-256." + "a" * 64


class CollectionBoundaryTests(unittest.TestCase):
    def test_label_rejects_surrogates_and_bad_limits(self):
        for value, limit in [("\ud800", 1024), ("x", "9"), ("x", True), ("x", 0), ("x", -1), ("x", 1.5)]:
            with self.assertRaises(ValueError):
                label(value, limit)
        label("ok", 2)

    def test_padded_exact_spelling_keys_rejected(self):
        # Oracle (#23661): relation, property key and source locator are
        # exact-spelling keys, so padded forms are lookalikes distinct
        # from the unpadded key and must fail closed; display label and
        # note remain padded-prose tolerant.
        for padded in (" cites", "cites ", " cites "):
            with self.subTest(padded=padded):
                with self.assertRaises(ValueError):
                    validate({"kind": "link", "from": SUBJECT, "to": SUBJECT,
                              "relation": padded, "note": ""})
                with self.assertRaises(ValueError):
                    validate({"kind": "property", "subject": SUBJECT,
                              "key": padded, "value": 1})
                with self.assertRaises(ValueError):
                    _sources([padded])
                with self.assertRaises(ValueError):
                    validate({"kind": "file", "hash": SUBJECT, "size": 0,
                              "label": "note", "sources": [padded],
                              "format": "bytes"})
        validate({"kind": "link", "from": SUBJECT, "to": SUBJECT,
                  "relation": "cites", "note": " padded note "})
        validate({"kind": "property", "subject": SUBJECT, "key": "cites",
                  "value": 1})
        validate({"kind": "file", "hash": SUBJECT, "size": 0,
                  "label": " padded label ", "sources": ["cites"],
                  "format": "bytes"})
        self.assertEqual(_sources(["cites"]), ["cites"])

    def test_validate_property_rejects_surrogate_value(self):
        with self.assertRaises(ValueError):
            validate({"kind": "property", "subject": SUBJECT, "key": "k", "value": "\ud800"})
        validate({"kind": "property", "subject": SUBJECT, "key": "k", "value": ""})

    def test_require_path_rejects_surrogates(self):
        with self.assertRaises(ValueError):
            _require_path("/tmp/\ud800", "path")

    def test_sources_capped_and_label_checked(self):
        with self.assertRaises(ValueError):
            _sources([str(i) for i in range(65)])
        with self.assertRaises(ValueError):
            _sources(["\ud800"])
        self.assertEqual(_sources(["b", "a"]), ["a", "b"])

    def test_file_sizes_reach_the_shared_safe_integer_limit(self):
        # Oracle: JavaScript's Number.MAX_SAFE_INTEGER, the limit graph/pack.mjs
        # and portable_graph.rs share.
        self.assertEqual(MAX_PAYLOAD, 9007199254740991)
        base = {"kind": "file", "hash": SUBJECT, "label": "big", "sources": [], "format": "bytes"}
        for size in ((1 << 30) + 1, 5 << 30, MAX_PAYLOAD):
            validate({**base, "size": size})
        for size in (MAX_PAYLOAD + 1, -1, True, 1.0):
            with self.assertRaises(ValueError):
                validate({**base, "size": size})

    def test_copy_exact_size_capped(self):
        with self.assertRaises(ValueError):
            copy_exact(io.BytesIO(b""), None, MAX_PAYLOAD + 1)

    def test_encode_decode_failures_are_value_errors(self):
        with self.assertRaises(ValueError):
            decode(b"\xff")
        with self.assertRaises(ValueError):
            encode({"x": "\ud800"})


class CollectionFilesystemShapeTests(unittest.TestCase):
    """Filesystem-shape paths fail closed with ValueError (#23639)."""

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.file = self.root / "afile"
        self.file.write_bytes(b"payload")

    def test_root_shapes_fail_closed(self):
        for bad in (self.file, self.file / "child", self.root / ("x" * 5000)):
            with self.subTest(bad=str(bad)[:40]):
                with self.assertRaises(ValueError):
                    Collection(bad)
        # An existing collection root still reopens.
        Collection(self.root / "col").close()
        Collection(self.root / "col").close()

    def test_add_and_unpack_require_regular_files(self):
        collection = Collection(self.root / "col")
        self.addCleanup(collection.close)
        for bad in (self.root, self.root / "missing"):
            with self.subTest(bad=str(bad)):
                with self.assertRaises(ValueError):
                    collection.add(bad)
                with self.assertRaises(ValueError):
                    collection.unpack(bad)
        if hasattr(os, "mkfifo"):
            fifo = self.root / "fifo"
            os.mkfifo(fifo)
            # Must refuse, never block opening the FIFO.
            with self.assertRaises(ValueError):
                collection.add(fifo)
            with self.assertRaises(ValueError):
                collection.unpack(fifo)

    def test_pack_stage_publish_shapes_fail_closed(self):
        collection = Collection(self.root / "col")
        self.addCleanup(collection.close)
        with self.assertRaises(ValueError):
            collection.pack(self.file)
        with self.assertRaises(ValueError):
            collection.pack(self.root / "no-dir" / "out.pack")
        with self.assertRaises(ValueError):
            collection.stage(io.BytesIO(b"hi"), 2, self.file)
        key = "content/raw-blake3-256." + "0" * 64
        with self.assertRaises(ValueError):
            collection.publish({key: self.root / "missing"})
        with self.assertRaises(ValueError):
            collection.publish({key: self.root})

    def test_regular_file_round_trip_still_works(self):
        collection = Collection(self.root / "col")
        self.addCleanup(collection.close)
        collection.add(self.file)
        pack = self.root / "out.pack"
        self.assertEqual(collection.pack(pack, full=True), 1)
        other = Collection(self.root / "other")
        self.addCleanup(other.close)
        self.assertEqual(other.unpack(pack), 1)
        self.assertEqual(other.missing(), [])


if __name__ == "__main__":
    unittest.main()
