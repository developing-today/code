import importlib.util
import json
import pathlib
import sys
import unittest

_PATH = pathlib.Path(__file__).resolve().parents[1] / "rfc9264_linkset.py"
_spec = importlib.util.spec_from_file_location("rfc9264_linkset", _PATH)
mod = importlib.util.module_from_spec(_spec)
sys.modules[_spec.name] = mod
_spec.loader.exec_module(mod)

DOC = json.dumps(
    {
        "linkset": [
            {
                "anchor": "https://example.com/",
                "author": [{"href": "https://example.com/author", "title": "Author"}],
                "item": [
                    {
                        "href": "https://example.com/item/1",
                        "title*": {"language": "de", "value": "Eintrag ü"},
                        "type": "text/html",
                        "hreflang": ["de"],
                    }
                ],
            },
            {"service-desc": [{"href": "/openapi.json", "type": "application/json"}]},
        ]
    }
)


class LinksetJsonTests(unittest.TestCase):
    def test_parse_preserves_anchor_rel_and_title_star(self):
        contexts = mod.parse_linkset_json(DOC)
        self.assertEqual(contexts[0].anchor, "https://example.com/")
        self.assertEqual(contexts[0].relations["author"][0].title, "Author")
        item = contexts[0].relations["item"][0]
        self.assertEqual(item.title_star, ("de", "Eintrag ü"))
        self.assertEqual(item.hreflang, ["de"])
        self.assertIsNone(contexts[1].anchor)

    def test_round_trip_json_text_json(self):
        text = mod.transcode_json_to_text(DOC)
        self.assertIn('anchor="https://example.com/"', text)
        self.assertIn("title*=UTF-8'de'Eintrag%20%C3%BC", text)
        again = mod.parse_linkset_json(mod.transcode_text_to_json(text))
        first = mod.parse_linkset_json(DOC)
        self.assertEqual(again[0].anchor, first[0].anchor)
        self.assertEqual(
            again[0].relations["item"][0].title_star,
            first[0].relations["item"][0].title_star,
        )
        self.assertEqual(again[1].relations["service-desc"][0].href, "/openapi.json")

    def test_malformed_documents_rejected(self):
        for bad in (
            "[]",
            "{}",
            '{"linkset": []}',
            '{"linkset": [{"anchor": "https://e/"}]}',
            '{"linkset": [{"item": [{"title": "no href"}]}]}',
            '{"linkset": [{"item": "not-an-array"}]}',
            '{"linkset": [{"bad rel!": [{"href": "/x"}]}]}',
            '{"linkset": [{"item": [{"href": "/x", "hreflang": ["not a tag"]}]}]}',
            "not json",
        ):
            with self.assertRaises(mod.LinksetError, msg=bad):
                mod.parse_linkset_json(bad)

    def test_text_form_parsing_and_grouping_by_anchor(self):
        contexts = mod.parse_linkset_text(
            '</a>; rel="item"; anchor="https://e/", '
            '</b>; rel="item author"; anchor="https://e/", '
            '</c>; rel="next"'
        )
        self.assertEqual(len(contexts), 2)
        self.assertEqual(len(contexts[0].relations["item"]), 2)
        self.assertEqual(len(contexts[0].relations["author"]), 1)
        self.assertIsNone(contexts[1].anchor)

    def test_text_form_rejects_missing_rel_and_unquoted_garbage(self):
        for bad in ("</a>", '</a>; title="x"', "not-a-link", ""):
            with self.assertRaises(mod.LinksetError, msg=bad):
                mod.parse_linkset_text(bad)


class ExtValueTests(unittest.TestCase):
    def test_decode_utf8_and_legacy_charset(self):
        self.assertEqual(
            mod.decode_ext_value("UTF-8'de'Eintrag%20%C3%BC"), ("de", "Eintrag ü")
        )
        self.assertEqual(mod.decode_ext_value("ISO-8859-1''caf%E9"), ("", "café"))
        self.assertEqual(mod.encode_ext_value("café", "fr"), "UTF-8'fr'caf%C3%A9")

    def test_invalid_charset_and_encoding_rejected(self):
        for bad in (
            "KOI8-R''abc",  # unsupported charset
            "UTF-8'de",  # missing separator
            "UTF-8'de'bad%2",  # truncated escape
            "UTF-8'de'bad%zz",  # non-hex escape
            "UTF-8'de'has space",  # raw space must be encoded
            "UTF-8'de'%C3%28",  # invalid UTF-8 payload
            "UTF-8'not a tag'abc",  # invalid language
        ):
            with self.assertRaises(mod.LinksetError, msg=bad):
                mod.decode_ext_value(bad)


if __name__ == "__main__":
    unittest.main()
