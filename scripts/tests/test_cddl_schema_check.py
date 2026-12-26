"""CDDL schema check tests (#25948)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "cddl_schema_check.py"
spec = importlib.util.spec_from_file_location("cddl_schema_check", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class CddlSchemaCheckTest(unittest.TestCase):
    def test_sound_schema_clean(self):
        text = (
            "person = { name: tstr .size (1..64), age: uint .lt 150, "
            "? nickname: tstr, tags: [* tstr] }\nscore = 0..100"
        )
        self.assertEqual(mod.check_schema(text), [])

    def test_group_vs_type_classification(self):
        schema = mod.parse_rules("g = (a: uint, b: tstr)\nt = uint")
        self.assertEqual(schema.rules["g"].kind, "group")
        self.assertEqual(schema.rules["t"].kind, "type")

    def test_group_used_as_type_flagged(self):
        text = "pair = (a: uint, b: uint)\nwrapper = pair"
        self.assertTrue(any("group rule" in f for f in mod.check_schema(text)))

    def test_inverted_occurrence_flagged(self):
        text = "x = { a: {5,2} tstr }"
        self.assertTrue(any("occurrence" in f for f in mod.check_schema(text)))

    def test_range_whitespace_flagged(self):
        text = "x = 1 .. 10"
        self.assertTrue(any("whitespace" in f for f in mod.check_schema(text)))

    def test_empty_exclusive_range_flagged(self):
        text = "x = 5...5"
        self.assertTrue(any("empty" in f for f in mod.check_schema(text)))

    def test_control_operator_wrong_base(self):
        text = 'x = { a: uint .regexp "a+" }'
        self.assertTrue(any(".regexp" in f for f in mod.check_schema(text)))

    def test_undefined_reference_flagged(self):
        text = "x = { a: missing-rule }"
        self.assertTrue(any("undefined" in f for f in mod.check_schema(text)))


if __name__ == "__main__":
    unittest.main()
