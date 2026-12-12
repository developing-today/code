"""Regression tests: malformed corpus values must never reach generated Roc."""
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location(
    "key_parity_generate", Path(__file__).with_name("key-parity-generate.py")
)
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)


def press(modifiers=(), key=None, kind="Press"):
    return {"press": {"kind": kind, "modifiers": list(modifiers),
                      "key": key if key is not None else {"named": "Enter"}}}


class KeyParityGenerateTests(unittest.TestCase):
    def test_valid_events_generate_unchanged(self):
        self.assertEqual(
            MODULE.event_expr(press(["Shift", "Alt"])),
            'Key.event_named(NamedEnter, [Shift, Alt], "")',
        )
        self.assertEqual(
            MODULE.event_expr(press(key={"scalar": "x"})),
            'Key.event_scalar("x", [], "")',
        )
        self.assertEqual(MODULE.event_expr({"unknown": "zz"}), 'EventUnknown("zz")')

    def test_injection_shaped_values_are_refused(self):
        bad = [
            press(["Shift] , evil_expr , ["]),
            press(key={"named": "Enter, evil_expr)"}),
            press(key={"named": "Enter "}),
            press(["Shift", "Shift"]),
            press("Shift"),
            press(key={"named": "Enter", "scalar": "x"}),
            press(key={}),
            press(kind="Release"),
            {"unknown": 123},
            {"unknown": "x", "press": {}},
            "not-an-event",
        ]
        for event in bad:
            with self.subTest(event=event), self.assertRaises(SystemExit):
                MODULE.event_expr(event)

    def test_roc_str_refuses_non_strings_and_surrogates(self):
        for value in (123, None, ["x"], "\ud800"):
            with self.subTest(value=repr(value)), self.assertRaises(SystemExit):
                MODULE.roc_str(value)

    def test_roc_str_escapes_interpolation(self):
        # Roc interpolation is ${...}; fixture text must stay literal.
        self.assertEqual(MODULE.roc_str("a ${evil} b"), '"a \\u(24){evil} b"')
        self.assertEqual(MODULE.roc_str("$x $$"), '"$x $$"')
        self.assertEqual(MODULE.roc_str("$(evil)"), '"\\u(24)(evil)"')
        self.assertEqual(
            MODULE.event_expr({"unknown": "${evil}"}),
            'EventUnknown("\\u(24){evil}")',
        )

    def test_scalar_key_must_be_one_character(self):
        for scalar in ("", "ab", 123, None):
            with self.subTest(scalar=scalar), self.assertRaises(SystemExit):
                MODULE.event_expr(press(key={"scalar": scalar}))

    def test_expected_must_be_a_list(self):
        with self.assertRaises(SystemExit):
            MODULE.expected_expr("x")

    def run_generator(self, corpus_text):
        with tempfile.TemporaryDirectory() as tmp:
            corpus = Path(tmp) / "corpus.json"
            if isinstance(corpus_text, bytes):
                corpus.write_bytes(corpus_text)
            else:
                corpus.write_text(corpus_text, encoding="utf-8")
            key_roc = Path(tmp) / "Key.roc"
            key_roc.write_text("# fixture\n", encoding="utf-8")
            return subprocess.run(
                [sys.executable,
                 str(Path(__file__).with_name("key-parity-generate.py")),
                 str(corpus), str(key_roc), str(Path(tmp) / "out.roc")],
                capture_output=True, text=True,
            )

    def test_extra_and_duplicate_keys_are_refused(self):
        case = {"name": "c", "input": "a",
                "expected": [press(key={"scalar": "a"})],
                "browser": {"bytes": "a", "key": "a", "shiftKey": True}}
        valid = json.dumps({"profile": "kitty-disambiguate-v1",
                            "cases": [case] * 40})
        self.assertEqual(self.run_generator(valid).returncode, 0)
        extra_top = json.dumps({"cases": [case] * 40, "surprise": 1})
        extra_case = json.dumps(
            {"cases": [dict(case, bogus=2)] + [case] * 39})
        extra_browser = json.dumps({"cases": [
            dict(case, browser={"bytes": "a", "extra": 1})] + [case] * 39})
        duplicate = ('{"cases": ' + json.dumps([case] * 40)
                     + ', "cases": ' + json.dumps([case] * 40) + "}")
        for text in (extra_top, extra_case, extra_browser, duplicate):
            with self.subTest(text=text[:60]):
                result = self.run_generator(text)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("key-parity-generate:", result.stderr)
                self.assertNotIn("Traceback", result.stderr)

    def test_malformed_corpus_refuses_without_traceback(self):
        for payload in ("{not json", b'{"cases": "\xff"}',
                        "[" * 10000 + "]" * 10000):
            with self.subTest(payload=repr(payload)[:40]):
                result = self.run_generator(payload)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("key-parity-generate:", result.stderr)
                self.assertNotIn("Traceback", result.stderr)

    def test_checked_in_corpus_still_generates(self):
        corpus = Path(__file__).parents[3] / "doc/kitty-disambiguate-v1-fixtures.json"
        if not corpus.is_file():
            self.skipTest("corpus not in this checkout")
        with tempfile.TemporaryDirectory() as tmp:
            key_roc = Path(tmp) / "Key.roc"
            key_roc.write_text("# fixture\n", encoding="utf-8")
            out = Path(tmp) / "out.roc"
            result = subprocess.run(
                [sys.executable, str(Path(__file__).with_name("key-parity-generate.py")),
                 str(corpus), str(key_roc), str(out)],
                capture_output=True, text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("expect parity_events(", out.read_text(encoding="utf-8"))


class PathDiagnosticTests(unittest.TestCase):
    # A newline-bearing argv path must not forge a second diagnostic
    # line, and a NUL-bearing path must refuse cleanly, not traceback.
    def test_newline_path_stays_one_line(self):
        result = subprocess.run(
            [sys.executable,
             str(Path(__file__).with_name("key-parity-generate.py")),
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


class CorpusMetadataTests(unittest.TestCase):
    def test_garbage_metadata_is_refused(self):
        bad = [
            {"profile": {"x": 1}}, {"profile": "other-v9"},
            {"profile": ""}, {"spec": [1]}, {"spec_verified": None},
            {"spec_verified": "2026-13-40"}, {"spec_verified": "soon"},
            {"design": 42}, {"implementation": []}, {"note": {"n": 1}},
            {"projection_cases": "garbage"}, {"projection_cases": []},
            {"projection_cases": [{"name": "a"}]},
            {"projection_cases": [{"name": "", "event": press(),
                                    "legacy": {"tag": "Tab"}}]},
            {"projection_cases": [
                {"name": "a", "event": press(), "legacy": {"tag": "Tab"}},
                {"name": "a", "event": press(), "legacy": {"tag": "Tab"}}]},
            {"projection_cases": [{"name": "a", "event": {"unknown": 1},
                                    "legacy": {"tag": "Tab"}}]},
            {"projection_cases": [{"name": "a", "event": press(),
                                    "legacy": {"tag": 1}}]},
            {"projection_cases": [{"name": "a", "event": press(),
                                    "legacy": {"tag": "Ctrl", "value": 1}}]},
            {"projection_cases": [{"name": "a", "event": press(),
                                    "legacy": {"tag": "Tab", "x": 1}}]},
        ]
        for corpus in bad:
            with self.subTest(corpus=corpus), self.assertRaises(SystemExit):
                MODULE.validate_corpus_metadata(corpus)

    def test_checked_in_shaped_metadata_is_accepted(self):
        MODULE.validate_corpus_metadata({
            "profile": "kitty-disambiguate-v1",
            "spec": "https://example.invalid/",
            "spec_verified": "2026-11-02",
            "design": "doc/x.md", "implementation": "Key.roc",
            "note": "mirror",
            "projection_cases": [
                {"name": "legacy-tab", "event": press(),
                 "legacy": {"tag": "Tab"}},
                {"name": "ctrl", "event": press(["Control"]),
                 "legacy": {"tag": "Ctrl", "value": "i"}},
            ],
        })
        MODULE.validate_corpus_metadata({})  # metadata is optional


if __name__ == "__main__":
    unittest.main()
