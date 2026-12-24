"""HTTP 414 conformance tests (#25951)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "http_414.py"
spec = importlib.util.spec_from_file_location("http_414", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)
L = mod.Limits(max_uri_bytes=100, max_header_bytes=200, max_content_bytes=300)


class Http414Test(unittest.TestCase):
    def test_within_limits_passes(self):
        self.assertIsNone(mod.classify(100, 200, 300, L))

    def test_uri_too_long_is_414(self):
        self.assertEqual(mod.classify(101, 0, 0, L), 414)

    def test_headers_are_431_not_414(self):
        self.assertEqual(mod.classify(0, 201, 0, L), 431)

    def test_content_is_413_not_414(self):
        self.assertEqual(mod.classify(0, 0, 301, L), 413)

    def test_uri_checked_first(self):
        self.assertEqual(mod.classify(101, 201, 301, L), 414)

    def test_legacy_reason_phrase_ignored(self):
        self.assertEqual(
            mod.parse_status_line("HTTP/1.1 414 Request-URI Too Long"), 414
        )
        self.assertEqual(mod.parse_status_line("HTTP/1.1 414 URI Too Long"), 414)
        self.assertEqual(mod.parse_status_line("HTTP/1.0 414"), 414)
        with self.assertRaises(ValueError):
            mod.parse_status_line("414 URI Too Long")

    def test_heuristic_cacheability(self):
        self.assertTrue(mod.cacheable(414))
        self.assertFalse(mod.cacheable(413))
        self.assertFalse(mod.cacheable(431))

    def test_explicit_directives_win(self):
        self.assertFalse(mod.cacheable(414, {"Cache-Control": "no-store"}))
        self.assertTrue(mod.cacheable(413, {"Cache-Control": "max-age=60"}))


if __name__ == "__main__":
    unittest.main()
