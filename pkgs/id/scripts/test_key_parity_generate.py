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


if __name__ == "__main__":
    unittest.main()
