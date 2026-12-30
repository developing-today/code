"""RFC 6902 JSON Patch allowlist/rollback tests (#26481)."""

import copy
import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc6902_json_patch.py"
spec = importlib.util.spec_from_file_location("rfc6902_json_patch", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class JsonPatchTest(unittest.TestCase):
    def test_all_operations(self):
        doc = {"a": {"b": 1}, "list": [1, 2], "gone": True}
        result = mod.apply_patch(
            doc,
            [
                {"op": "test", "path": "/a/b", "value": 1},
                {"op": "replace", "path": "/a/b", "value": 2},
                {"op": "add", "path": "/list/-", "value": 3},
                {"op": "add", "path": "/list/0", "value": 0},
                {"op": "copy", "from": "/a/b", "path": "/a/c"},
                {"op": "move", "from": "/gone", "path": "/moved"},
                {"op": "remove", "path": "/list/1"},
            ],
        )
        self.assertEqual(
            result, {"a": {"b": 2, "c": 2}, "list": [0, 2, 3], "moved": True}
        )
        self.assertEqual(doc, {"a": {"b": 1}, "list": [1, 2], "gone": True})

    def test_atomic_rollback_on_failure(self):
        doc = {"a": 1, "b": 2}
        original = copy.deepcopy(doc)
        with self.assertRaises(mod.PatchError) as ctx:
            mod.apply_patch(
                doc,
                [
                    {"op": "replace", "path": "/a", "value": 99},
                    {"op": "test", "path": "/b", "value": "wrong"},
                ],
            )
        self.assertEqual(ctx.exception.op_index, 1)
        self.assertEqual(doc, original)

    def test_allowlist_segment_wise(self):
        doc = {"profile": {"name": "x"}, "administrator": True, "admin": {}}
        result = mod.apply_patch(
            doc,
            [{"op": "replace", "path": "/profile/name", "value": "y"}],
            allowlist=["/profile"],
        )
        self.assertEqual(result["profile"]["name"], "y")
        # /admin must not authorise /administrator (segment comparison).
        with self.assertRaises(mod.PatchError):
            mod.apply_patch(
                doc,
                [{"op": "replace", "path": "/administrator", "value": False}],
                allowlist=["/admin"],
            )
        # move/copy sources are authorised too.
        with self.assertRaises(mod.PatchError):
            mod.apply_patch(
                doc,
                [{"op": "copy", "from": "/administrator", "path": "/profile/stolen"}],
                allowlist=["/profile"],
            )
        with self.assertRaises(mod.PatchError):
            mod.apply_patch(
                doc,
                [{"op": "replace", "path": "/profile/name", "value": "z"}],
                allowlist=[],
            )

    def test_limits(self):
        doc = {"a": {"b": {"c": 1}}}
        with self.assertRaises(mod.PatchError):
            mod.apply_patch(
                doc, [{"op": "test", "path": "/a", "value": {}}] * 3, max_operations=2
            )
        with self.assertRaises(mod.PatchError):
            mod.apply_patch(
                doc, [{"op": "replace", "path": "/a/b/c", "value": 2}], max_depth=2
            )

    def test_post_patch_schema_validation_rolls_back(self):
        doc = {"age": 30}

        def validate(candidate):
            return [] if candidate["age"] >= 0 else ["age must be >= 0"]

        with self.assertRaises(mod.PatchError):
            mod.apply_patch(
                doc, [{"op": "replace", "path": "/age", "value": -1}], validate=validate
            )
        self.assertEqual(doc, {"age": 30})
        self.assertEqual(
            mod.apply_patch(
                doc, [{"op": "replace", "path": "/age", "value": 31}], validate=validate
            ),
            {"age": 31},
        )

    def test_pointer_escaping_and_root(self):
        doc = {"a/b": {"m~n": 1}}
        result = mod.apply_patch(
            doc, [{"op": "replace", "path": "/a~1b/m~0n", "value": 2}]
        )
        self.assertEqual(result, {"a/b": {"m~n": 2}})
        self.assertEqual(
            mod.apply_patch(doc, [{"op": "add", "path": "", "value": {"new": 1}}]),
            {"new": 1},
        )
        with self.assertRaises(mod.PatchError):
            mod.apply_patch(doc, [{"op": "remove", "path": ""}])

    def test_invalid_operations(self):
        doc = {"list": [1], "a": {"b": 1}}
        bad_patches = [
            [{"op": "frobnicate", "path": "/a"}],
            [{"op": "replace", "path": "/missing", "value": 1}],
            [{"op": "remove", "path": "/list/-"}],
            [{"op": "add", "path": "/list/5", "value": 1}],
            [{"op": "add", "path": "/list/01", "value": 1}],
            [{"op": "move", "from": "/a", "path": "/a/b/c"}],
            [{"op": "test", "path": "/list/0", "value": True}],  # 1 is not true
            [{"op": "add", "path": "relative", "value": 1}],
        ]
        for patch in bad_patches:
            with self.subTest(patch=patch):
                with self.assertRaises(mod.PatchError):
                    mod.apply_patch(doc, patch)
        self.assertEqual(doc, {"list": [1], "a": {"b": 1}})


if __name__ == "__main__":
    unittest.main()
