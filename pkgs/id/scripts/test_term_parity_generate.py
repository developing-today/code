"""Regression tests: malformed fixture values must never reach generated Roc."""
import importlib.util
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location(
    "term_parity_generate", Path(__file__).with_name("term-parity-generate.py")
)
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)


class TermParityGenerateTests(unittest.TestCase):
    def test_valid_frame_generates_unchanged(self):
        self.assertEqual(
            MODULE.frame_expr(3, 1, [{"x": 1, "y": 0, "text": "x", "fg": 9, "bold": True}]),
            'Screen.put_text(Screen.new(3, 1), 1, 0, "x", '
            "{ fg: 9, bg: 0, bold: Bool.True })",
        )
        self.assertEqual(MODULE.frame_expr(2, 2, []), "Screen.new(2, 2)")

    def test_injection_shaped_values_are_refused(self):
        bad = [
            ("1, evil", 2, []),
            (1, "2) , evil", []),
            (True, 1, []),
            (1.0, 1, []),
            (0, 1, []),
            (3, 1, "writes"),
            (3, 1, [{"x": "0, evil", "y": 0, "text": "hi"}]),
            (3, 1, [{"x": 0, "y": -1, "text": "hi"}]),
            (3, 1, [{"x": 0, "y": 0, "text": "hi", "fg": "0} , evil"}]),
            (3, 1, [{"x": 0, "y": 0, "text": "hi", "fg": 256}]),
            (3, 1, [{"x": 0, "y": 0, "text": "hi", "bold": "false"}]),
            (3, 1, [{"x": 0, "y": 0, "text": 123}]),
            (3, 1, [{"x": 0, "y": 0}]),
            (3, 1, [{"x": 0, "y": 0, "text": "hi", "evil": 1}]),
        ]
        for width, height, writes in bad:
            with self.subTest(width=width, height=height, writes=writes), \
                    self.assertRaises(SystemExit):
                MODULE.frame_expr(width, height, writes)

    def test_roc_str_refuses_non_strings_and_surrogates(self):
        for value in (123, None, ["x"], "\ud800"):
            with self.subTest(value=repr(value)), self.assertRaises(SystemExit):
                MODULE.roc_str(value)

    def test_roc_str_escapes_interpolation(self):
        # Roc interpolation is ${...}; fixture text must stay literal.
        self.assertEqual(MODULE.roc_str("a ${evil} b"), '"a \\u(24){evil} b"')
        self.assertEqual(MODULE.roc_str("$x $$"), '"$x $$"')
        self.assertEqual(
            MODULE.frame_expr(3, 1, [{"x": 0, "y": 0, "text": "${evil}"}]),
            'Screen.put_text(Screen.new(3, 1), 0, 0, "\\u(24){evil}", '
            "{ fg: 0, bg: 0, bold: Bool.False })",
        )

    def test_checked_in_fixtures_still_generate(self):
        fixtures = Path(__file__).parents[1] / "test-data/paint-primary-fixtures.json"
        if not fixtures.is_file():
            self.skipTest("fixtures not in this checkout")
        with tempfile.TemporaryDirectory() as tmp:
            term_roc = Path(tmp) / "Term.roc"
            term_roc.write_text("# fixture\n", encoding="utf-8")
            out = Path(tmp) / "out.roc"
            result = subprocess.run(
                [sys.executable, str(Path(__file__).with_name("term-parity-generate.py")),
                 str(fixtures), str(term_roc), str(out)],
                capture_output=True, text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("expect Term.paint_primary(", out.read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
