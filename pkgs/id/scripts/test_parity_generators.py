#!/usr/bin/env python3
"""Boundary tests for key-parity-generate.py and term-parity-generate.py."""

import importlib.util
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
        for module in (key, term):
            self.assertEqual(module.roc_str("a$(evil)b"), r'"a\u(24)(evil)b"')
            self.assertEqual(module.roc_str("$("), r'"\u(24)("')

    def test_plain_dollar_and_escapes_unchanged(self):
        for module in (key, term):
            self.assertEqual(module.roc_str("cost $5"), '"cost $5"')
            self.assertEqual(module.roc_str('a"b\\c'), r'"a\"b\\c"')


class KeyParityRefusalTests(unittest.TestCase):
    def assert_refused(self, fn, *args):
        with self.assertRaises(SystemExit):
            fn(*args)

    def test_empty_expected_refused(self):
        self.assert_refused(key.expected_expr, [])
        self.assert_refused(key.expected_expr, "nope")

    def test_empty_or_multichar_scalar_refused(self):
        for scalar in ("", "ab", None, 1):
            event = {"press": {"key": {"scalar": scalar}, "modifiers": [], "kind": "Press"}}
            self.assert_refused(key.event_expr, event)

    def test_empty_unknown_refused(self):
        self.assert_refused(key.event_expr, {"unknown": ""})
        self.assert_refused(key.event_expr, {"unknown": None})

    def test_valid_events_still_render(self):
        event = {"press": {"key": {"scalar": "a"}, "modifiers": ["Shift"], "kind": "Press"}}
        self.assertIn("event_scalar", key.event_expr(event))
        self.assertIn("EventUnknown", key.event_expr({"unknown": "\x1b[?"}))


if __name__ == "__main__":
    unittest.main()
