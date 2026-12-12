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

    def run_generator(self, fixtures_text):
        with tempfile.TemporaryDirectory() as tmp:
            fixtures = Path(tmp) / "fixtures.json"
            if isinstance(fixtures_text, bytes):
                fixtures.write_bytes(fixtures_text)
            else:
                fixtures.write_text(fixtures_text, encoding="utf-8")
            term_roc = Path(tmp) / "Term.roc"
            term_roc.write_text("# fixture\n", encoding="utf-8")
            return subprocess.run(
                [sys.executable,
                 str(Path(__file__).with_name("term-parity-generate.py")),
                 str(fixtures), str(term_roc), str(Path(tmp) / "out.roc")],
                capture_output=True, text=True,
            )

    def test_extra_and_duplicate_keys_are_refused(self):
        import json as _json
        case = {"name": "c", "width": 2, "height": 1, "prev": [],
                "next": [], "paint": "p", "full": "f"}
        valid = _json.dumps({"comment": "x", "cases": [case] * 10})
        self.assertEqual(self.run_generator(valid).returncode, 0)
        extra_top = _json.dumps({"cases": [case] * 10, "surprise": 1})
        extra_case = _json.dumps(
            {"cases": [dict(case, next_widht=3)] + [case] * 9})
        duplicate = ('{"cases": ' + _json.dumps([case] * 10)
                     + ', "cases": ' + _json.dumps([case] * 10) + "}")
        for text in (extra_top, extra_case, duplicate):
            with self.subTest(text=text[:60]):
                result = self.run_generator(text)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("term-parity-generate:", result.stderr)
                self.assertNotIn("Traceback", result.stderr)

    def test_malformed_fixtures_refuse_without_traceback(self):
        for payload in ("{not json", b'{"cases": "\xff"}',
                        "[" * 10000 + "]" * 10000):
            with self.subTest(payload=repr(payload)[:40]):
                result = self.run_generator(payload)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("term-parity-generate:", result.stderr)
                self.assertNotIn("Traceback", result.stderr)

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


class PathDiagnosticTests(unittest.TestCase):
    # A newline-bearing argv path must not forge a second diagnostic
    # line, and a NUL-bearing path must refuse cleanly, not traceback.
    def test_newline_path_stays_one_line(self):
        result = subprocess.run(
            [sys.executable,
             str(Path(__file__).with_name("term-parity-generate.py")),
             "missing\nRESULT verdict=PASS forged", "x", "y"],
            capture_output=True, text=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(len(result.stderr.strip().splitlines()), 1)
        self.assertNotIn("\nRESULT", result.stderr)

    def test_nul_path_refuses_cleanly(self):
        with self.assertRaises(SystemExit):
            MODULE._require_regular_file("bad\0path", "corpus")
        with self.assertRaises(SystemExit):
            MODULE._refuse_non_regular_output("bad\0path")


if __name__ == "__main__":
    unittest.main()
