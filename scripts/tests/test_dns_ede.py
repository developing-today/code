import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from dns_ede import (diagnostic, outcome_unchanged, parse_ede_option,
                     sanitize_extra_text)


def ede(code, text=b""):
    return code.to_bytes(2, "big") + text


class DnsEdeTests(unittest.TestCase):
    def test_parse_known_code(self):
        parsed = parse_ede_option(ede(6, b"bogus"))
        self.assertEqual(parsed.info_code, 6)
        self.assertEqual(parsed.name, "DNSSEC Bogus")
        self.assertEqual(parsed.extra_text, "bogus")

    def test_unknown_code_numeric(self):
        parsed = parse_ede_option(ede(65000))
        self.assertIn("65000", parsed.name)

    def test_truncated_is_none_not_crash(self):
        self.assertIsNone(parse_ede_option(b""))
        self.assertIsNone(parse_ede_option(b"\x00"))

    def test_invalid_utf8_replaced(self):
        parsed = parse_ede_option(ede(0, b"\xff\xfe"))
        self.assertIn("�", parsed.extra_text)

    def test_diagnostic_annotates_rcode(self):
        parsed = parse_ede_option(ede(15, b"blocked by policy"))
        line = diagnostic(5, parsed)
        self.assertTrue(line.startswith("rcode=5"))
        self.assertIn("ede=15 (Blocked)", line)

    def test_diagnostic_without_ede(self):
        self.assertEqual(diagnostic(3, None), "rcode=3")

    def test_rcode_handling_unchanged(self):
        parsed = parse_ede_option(ede(4, b"forged"))
        self.assertEqual(outcome_unchanged(2, parsed), 2)

    def test_extra_text_sanitized(self):
        dirty = "ok\x1b[31mred\x07\nforged log line"
        cleaned = sanitize_extra_text(dirty)
        self.assertNotIn("\x1b", cleaned)
        self.assertNotIn("\n", cleaned)
        self.assertLessEqual(len(sanitize_extra_text("x" * 999)), 257)


if __name__ == "__main__":
    unittest.main()
