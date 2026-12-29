import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from http_structured_fields_rfc9651 import (  # noqa: E402
    check_header_definition,
    parse_dictionary,
    parse_item,
    parse_list,
)


class TestStructuredFields(unittest.TestCase):
    def test_integer_and_params(self):
        kind, value, params = parse_item("42;foo=bar;flag")
        self.assertEqual((kind, value), ("integer", 42))
        self.assertEqual(params["foo"], ("token", "bar"))
        self.assertEqual(params["flag"], ("boolean", True))

    def test_decimal_string_boolean(self):
        self.assertEqual(parse_item("1.500")[0], "decimal")
        self.assertEqual(parse_item('"hello"')[1], "hello")
        self.assertEqual(parse_item("?1")[1], True)
        self.assertEqual(parse_item("?0")[1], False)

    def test_date_and_display_string(self):
        self.assertEqual(parse_item("@1659578233"), ("date", 1659578233, {}))
        self.assertEqual(parse_item('%"caf%c3%a9"')[0], "display-string")

    def test_byte_sequence(self):
        kind, value, _ = parse_item(":aGVsbG8=:")
        self.assertEqual((kind, value), ("bytes", b"hello"))

    def test_list(self):
        items = parse_list('"x", token, ?1, 3.14')
        self.assertEqual(
            [i[0] for i in items], ["string", "token", "boolean", "decimal"]
        )

    def test_dictionary(self):
        d = parse_dictionary("a=1, b=?0, c")
        self.assertEqual(d["a"][1], 1)
        self.assertEqual(d["b"][1], False)
        self.assertEqual(d["c"][1], True)

    def test_fail_closed(self):
        for bad in [
            "not a valid item!!",
            '"unterminated',
            "?2",
            ":not-base64!!:",
            "@tomorrow",
            "",
        ]:
            with self.assertRaises(ValueError, msg=bad):
                parse_item(bad)

    def test_header_definition_clean(self):
        self.assertEqual(
            check_header_definition(
                {
                    "name": "acme-priority",
                    "type": "dictionary",
                    "fail_closed_parser": True,
                    "value_types": ["integer"],
                }
            ),
            [],
        )

    def test_header_definition_findings(self):
        findings = check_header_definition(
            {
                "name": "X-Acme-Thing",
                "type": "free-form",
                "fail_closed_parser": False,
                "value_types": ["date"],
            }
        )
        self.assertEqual(len(findings), 4)

    def test_rfc9651_types_with_note_ok(self):
        self.assertEqual(
            check_header_definition(
                {
                    "name": "acme-when",
                    "type": "item",
                    "fail_closed_parser": True,
                    "value_types": ["date"],
                    "rfc9651_peer_note": True,
                }
            ),
            [],
        )


if __name__ == "__main__":
    unittest.main()
