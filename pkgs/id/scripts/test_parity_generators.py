#!/usr/bin/env python3
"""Boundary tests for key-parity-generate.py and term-parity-generate.py."""

import importlib.util
import os
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).parent


def load(name):
    spec = importlib.util.spec_from_file_location(name, HERE / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


key = load("key-parity-generate")
term = load("term-parity-generate")


class RocStrTests(unittest.TestCase):
    def test_interpolation_is_escaped(self):
        # Term-parity is this lane's half (#23559); key-parity roc_str is
        # BE769's #23558. ${...} is the live interpolation form here.
        self.assertEqual(term.roc_str("a${evil}b"), r'"a\u(24){evil}b"')
        self.assertEqual(term.roc_str("a$(evil)b"), r'"a\u(24)(evil)b"')
        self.assertEqual(term.roc_str("${"), r'"\u(24){"')

    def test_plain_dollar_and_escapes_unchanged(self):
        self.assertEqual(term.roc_str("cost $5"), '"cost $5"')
        self.assertEqual(term.roc_str('a"b\\c'), r'"a\"b\\c"')


class KeyParityRefusalTests(unittest.TestCase):
    def assert_refused(self, fn, *args):
        with self.assertRaises(SystemExit):
            fn(*args)

    def test_empty_expected_refused(self):
        self.assert_refused(key.expected_expr, [])
        self.assert_refused(key.expected_expr, "nope")

    def test_empty_unknown_refused(self):
        self.assert_refused(key.event_expr, {"unknown": ""})
        self.assert_refused(key.event_expr, {"unknown": None})

    def test_valid_events_still_render(self):
        event = {"press": {"key": {"scalar": "a"}, "modifiers": ["Shift"], "kind": "Press"}}
        self.assertIn("event_scalar", key.event_expr(event))
        self.assertIn("EventUnknown", key.event_expr({"unknown": "\x1b[?"}))


class ParityPathBoundaryTests(unittest.TestCase):
    # Boundary (#23675): FIFO fixture/source/output paths refuse with
    # SystemExit instead of hanging on open, and huge-digit JSON
    # refuses cleanly instead of leaking a plain ValueError traceback.
    def test_fifo_and_huge_digit_fixtures_refuse(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fifo = root / "fixtures.fifo"
            os.mkfifo(fifo)
            huge = root / "huge.json"
            huge.write_text('{"cases": ' + "9" * 5000 + "}")
            regular = root / "regular.json"
            regular.write_text('{"cases": []}')
            for module, loader in ((key, key.load_corpus),
                                   (term, term.load_fixtures)):
                with self.subTest(module=module.__name__):
                    with self.assertRaises(SystemExit):
                        loader(str(fifo))
                    with self.assertRaises(SystemExit):
                        loader(str(huge))
                    with self.assertRaises(SystemExit):
                        module._require_regular_file(str(fifo), "Roc source")
                    with self.assertRaises(SystemExit):
                        module._refuse_non_regular_output(str(fifo))
                    self.assertEqual(loader(str(regular)), {"cases": []})
                    # New output paths and regular overwrites stay fine.
                    module._refuse_non_regular_output(str(root / "new.roc"))
                    module._refuse_non_regular_output(str(regular))


if __name__ == "__main__":
    unittest.main()
