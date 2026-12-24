"""RFC 8785 JCS vectors (#26507). Oracle: RFC 8785 + ECMAScript numbers."""
import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc8785_jcs.py"
spec = importlib.util.spec_from_file_location("rfc8785_jcs", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class JcsTest(unittest.TestCase):
    def test_utf16_key_sorting(self):
        # U+1F600 encodes as surrogate D83D DE00; D83D < FFFD, so the
        # astral key sorts first (code-point order would reverse this).
        value = {"\ufffd": 1, "\U0001f600": 2}
        self.assertEqual(mod.canonicalize(value),
                         '{"\U0001f600":2,"\ufffd":1}')

    def test_number_boundaries(self):
        self.assertEqual(mod.canonicalize(-0.0), "0")
        self.assertEqual(mod.canonicalize(1e23), "1e+23")
        self.assertEqual(mod.canonicalize(1e21), "1e+21")
        self.assertEqual(mod.canonicalize(333333333.33333329),
                         "333333333.3333333")
        with self.assertRaises(ValueError):
            mod.canonicalize(float("nan"))

    def test_nested_no_whitespace(self):
        self.assertEqual(mod.canonicalize({"b": [1, True, None], "a": "x"}),
                         '{"a":"x","b":[1,true,null]}')


if __name__ == "__main__":
    unittest.main()
