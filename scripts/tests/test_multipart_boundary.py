"""Multipart boundary / CRLF parser tests (#27405)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "multipart_boundary.py"
spec = importlib.util.spec_from_file_location("multipart_boundary", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class MultipartBoundaryTest(unittest.TestCase):
    def test_delimiter_crlf_stripped_from_body(self):
        body = (
            b"--BB\r\nContent-Type: text/plain\r\n\r\nhello\r\n"
            b"--BB\r\nContent-Type: text/plain\r\n\r\nworld!\r\n--BB--\r\n"
        )
        parts = mod.parse_multipart(body, "BB")
        self.assertEqual([p.body for p in parts], [b"hello", b"world!"])

    def test_body_ending_in_crlf_keeps_one_crlf(self):
        # Body is "line\r\n": delimiter CRLF is the second one.
        body = b"--BB\r\nX-A: 1\r\n\r\nline\r\n\r\n--BB--"
        parts = mod.parse_multipart(body, "BB")
        self.assertEqual(parts[0].body, b"line\r\n")

    def test_missing_closing_terminator_rejected(self):
        body = b"--BB\r\nX-A: 1\r\n\r\nhello\r\n--BB\r\nX-A: 2\r\n\r\ntruncated"
        with self.assertRaises(ValueError):
            mod.parse_multipart(body, "BB")

    def test_boundary_like_content_is_not_delimiter(self):
        body = (
            b"--BB\r\nX-A: 1\r\n\r\n--BBnot-a-delimiter\r\n"
            b"mid --BB line\r\n--BB--junk\r\nstill body\r\n--BB--\r\n"
        )
        parts = mod.parse_multipart(body, "BB")
        self.assertEqual(len(parts), 1)
        self.assertIn(b"--BBnot-a-delimiter", parts[0].body)
        self.assertIn(b"still body", parts[0].body)

    def test_nested_distinct_boundary_parsed(self):
        inner = (
            b"--INNER\r\nContent-Type: text/plain\r\n\r\none\r\n"
            b"--INNER\r\nContent-Type: text/plain\r\n\r\ntwo\r\n--INNER--"
        )
        body = (
            b"--OUTER\r\nContent-Type: multipart/alternative; boundary=INNER\r\n\r\n"
            + inner
            + b"\r\n--OUTER--\r\n"
        )
        parts = mod.parse_multipart(body, "OUTER")
        self.assertEqual([c.body for c in parts[0].children], [b"one", b"two"])

    def test_nested_same_boundary_rejected(self):
        body = (
            b"--SAME\r\nContent-Type: multipart/mixed; boundary=SAME\r\n\r\n"
            b"--SAME\r\nX-A: 1\r\n\r\ninner\r\n--SAME--\r\n--SAME--\r\n"
        )
        with self.assertRaises(ValueError):
            mod.parse_multipart(body, "SAME")

    def test_preamble_epilogue_and_transport_padding(self):
        body = (
            b"preamble ignored\r\n--BB \t\r\nX-A: 1\r\n\r\nbody\r\n"
            b"--BB-- \r\nepilogue ignored"
        )
        parts = mod.parse_multipart(body, "BB")
        self.assertEqual(parts[0].body, b"body")
        self.assertEqual(parts[0].headers, {"x-a": "1"})

    def test_boundary_grammar(self):
        self.assertEqual(mod.validate_boundary("abc-123"), [])
        self.assertTrue(mod.validate_boundary(""))
        self.assertTrue(mod.validate_boundary("x" * 71))
        self.assertTrue(mod.validate_boundary("trailing "))
        self.assertTrue(mod.validate_boundary('bad"quote'))


if __name__ == "__main__":
    unittest.main()
