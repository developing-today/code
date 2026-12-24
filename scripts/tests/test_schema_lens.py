import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import schema_lens as sl  # noqa: E402


class SchemaLensTest(unittest.TestCase):
    def test_rename_add_roundtrip_and_immutability(self):
        ops = [{"op": "rename", "from": "name", "to": "title"},
               {"op": "add", "field": "tags", "default": []}]
        doc = {"name": "x"}
        migrated = sl.apply_lens(doc, ops)
        self.assertEqual(migrated, {"title": "x", "tags": []})
        self.assertEqual(doc, {"name": "x"})  # historical bytes untouched
        self.assertEqual(sl.apply_lens(migrated, sl.invert_ops(ops)), doc)

    def test_remove_inverse_readds_default(self):
        ops = [{"op": "remove", "field": "legacy", "default": "none"}]
        doc = {"legacy": "none", "keep": 1}
        self.assertEqual(sl.apply_lens(doc, ops), {"keep": 1})
        self.assertEqual(
            sl.apply_lens({"keep": 1}, sl.invert_ops(ops)), doc)

    def test_hoist_plunge_roundtrip(self):
        ops = [{"op": "hoist", "parent": "meta", "field": "author"}]
        doc = {"meta": {"author": "ada", "year": 2026}}
        hoisted = sl.apply_lens(doc, ops)
        self.assertEqual(hoisted,
                         {"meta": {"year": 2026}, "author": "ada"})
        self.assertEqual(sl.apply_lens(hoisted, sl.invert_ops(ops)), doc)
        solo = {"meta": {"author": "ada"}}
        self.assertEqual(sl.apply_lens(solo, ops), {"author": "ada"})

    def test_wrap_unwrap_and_extra_member_refusal(self):
        ops = [{"op": "wrap", "field": "body", "wrapper": "text"}]
        doc = {"body": "hello"}
        wrapped = sl.apply_lens(doc, ops)
        self.assertEqual(wrapped, {"body": {"text": "hello"}})
        self.assertEqual(sl.apply_lens(wrapped, sl.invert_ops(ops)), doc)
        with self.assertRaises(ValueError):
            sl.apply_lens({"body": {"text": "hi", "extra": 1}},
                          sl.invert_ops(ops))

    def test_convert_roundtrip_and_strictness(self):
        ops = [{"op": "convert", "field": "count", "to": "str"}]
        self.assertEqual(sl.apply_lens({"count": 42}, ops), {"count": "42"})
        self.assertEqual(
            sl.apply_lens({"count": "-7"}, sl.invert_ops(ops)),
            {"count": -7})
        with self.assertRaises(ValueError):
            sl.apply_lens({"count": "4.5"}, sl.invert_ops(ops))
        with self.assertRaises(ValueError):
            sl.apply_lens({"count": True}, ops)

    def test_collisions_and_missing_fields_refused(self):
        with self.assertRaises(ValueError):
            sl.apply_lens({"a": 1, "b": 2},
                          [{"op": "rename", "from": "a", "to": "b"}])
        with self.assertRaises(ValueError):
            sl.apply_lens({}, [{"op": "rename", "from": "a", "to": "b"}])
        with self.assertRaises(ValueError):
            sl.apply_lens({"a": 1},
                          [{"op": "add", "field": "a", "default": 0}])

    def test_lens_hash_content_addressed_and_bounded(self):
        ops = [{"op": "rename", "from": "a", "to": "b"}]
        self.assertEqual(sl.lens_hash(ops), sl.lens_hash(list(ops)))
        self.assertNotEqual(
            sl.lens_hash(ops),
            sl.lens_hash([{"op": "rename", "from": "a", "to": "c"}]))
        with self.assertRaises(ValueError):
            sl.lens_hash([{"op": "explode"}])
        with self.assertRaises(ValueError):
            sl.apply_lens({}, [{"op": "add", "field": str(i),
                                "default": i} for i in range(65)])


if __name__ == "__main__":
    unittest.main()
