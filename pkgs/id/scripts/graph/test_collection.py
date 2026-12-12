"""Boundary oracles for collection descriptor validation (#23557)."""
import io
import unittest

from collection import MAX_PAYLOAD, _require_path, _sources, copy_exact, decode, encode, label, validate

SUBJECT = "content/raw-blake3-256." + "a" * 64


class CollectionBoundaryTests(unittest.TestCase):
    def test_label_rejects_surrogates_and_bad_limits(self):
        for value, limit in [("\ud800", 1024), ("x", "9"), ("x", True), ("x", 0), ("x", -1), ("x", 1.5)]:
            with self.assertRaises(ValueError):
                label(value, limit)
        label("ok", 2)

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

    def test_copy_exact_size_capped(self):
        with self.assertRaises(ValueError):
            copy_exact(io.BytesIO(b""), None, MAX_PAYLOAD + 1)

    def test_encode_decode_failures_are_value_errors(self):
        with self.assertRaises(ValueError):
            decode(b"\xff")
        nested = current = []
        for _ in range(5000):
            child = []
            current.append(child)
            current = child
        with self.assertRaises(ValueError):
            encode(nested)


if __name__ == "__main__":
    unittest.main()
