"""RFC 9485 I-Regexp tests (#26529). Oracle: RFC 9485 ABNF."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc9485_iregexp.py"
spec = importlib.util.spec_from_file_location("rfc9485_iregexp", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class IRegexpTest(unittest.TestCase):
    def test_valid(self):
        for pattern in [
            r"[a-z]+",
            r"\d{4}-\d{2}",
            r"(ab|cd)*e?",
            r"[^x]y",
            r"a\.b",
            r"[\d\s]",
            "",
        ]:
            self.assertEqual(mod.validate(pattern), pattern)

    def test_rejected(self):
        for pattern in [
            r"^abc$",
            r"(?=x)y",
            r"(?:x)",
            r"(a)\1",
            r"\bword",
            r"a+?",
            r"[[:alpha:]]",
            r"\p{L}",
            r"a{3,2}",
            r"[a-",
        ]:
            with self.assertRaises(mod.IRegexpError, msg=pattern):
                mod.validate(pattern)

    def test_full_string_and_dot_rewrite(self):
        self.assertTrue(mod.full_match(r"a.c", "abc"))
        self.assertFalse(mod.full_match(r"a.c", "a\nc"))  # dot excludes LF
        self.assertFalse(mod.full_match(r"a.c", "xabcx"))  # anchored
        self.assertEqual(mod.to_python_pattern(r"a[.]c"), r"\A(?:a[.]c)\Z")


if __name__ == "__main__":
    unittest.main()
