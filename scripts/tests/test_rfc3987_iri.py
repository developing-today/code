"""RFC 3987 IRI tests (#27286). Oracle: RFC 3987 sections 2.2, 3.1,
3.2 and 4.1."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc3987_iri.py"
spec = importlib.util.spec_from_file_location("rfc3987_iri", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class Rfc3987Test(unittest.TestCase):
    def test_iri_to_uri_percent_encodes_utf8(self):
        self.assertEqual(
            mod.iri_to_uri("https://example.com/café"),
            "https://example.com/caf%C3%A9",
        )
        self.assertEqual(
            mod.iri_to_uri("https://example.com/\U0001f600"),
            "https://example.com/%F0%9F%98%80",
        )
        # Existing triplets pass through (normalised), never doubled.
        self.assertEqual(
            mod.iri_to_uri("https://example.com/caf%c3%a9"),
            "https://example.com/caf%C3%A9",
        )

    def test_bidi_controls_rejected_both_directions(self):
        for cp in (0x061C, 0x200E, 0x200F, 0x202A, 0x202E, 0x2066, 0x2069):
            iri = "https://example.com/" + chr(cp) + "x"
            with self.assertRaises(mod.IriError, msg=hex(cp)):
                mod.iri_to_uri(iri)
            encoded = "".join(f"%{b:02X}" for b in chr(cp).encode("utf-8"))
            with self.assertRaises(mod.IriError, msg=encoded):
                mod.uri_to_iri("https://example.com/" + encoded + "x")

    def test_invalid_characters_refused_not_encoded(self):
        for iri in (
            "https://example.com/a b",
            "https://example.com/<script>",
            'https://example.com/"q"',
            "https://example.com/\\path",
            "https://example.com/%zz",
            "https://example.com/%1",
        ):
            with self.assertRaises(mod.IriError, msg=iri):
                mod.iri_to_uri(iri)

    def test_non_ucschar_refused(self):
        # U+FFFE / U+FFFF are outside ucschar; U+0085 (NEL) likewise.
        for cp in (0x0085, 0xFFFE, 0xFFFF, 0x1FFFE):
            with self.assertRaises(mod.IriError, msg=hex(cp)):
                mod.iri_to_uri("https://example.com/" + chr(cp))

    def test_uri_to_iri_decodes_only_iri_characters(self):
        self.assertEqual(
            mod.uri_to_iri("https://example.com/caf%C3%A9"),
            "https://example.com/café",
        )
        # Percent-encoded ASCII stays encoded (section 3.2).
        self.assertEqual(
            mod.uri_to_iri("https://example.com/%41%2F"),
            "https://example.com/%41%2F",
        )
        # Invalid UTF-8 stays encoded rather than erroring.
        self.assertEqual(
            mod.uri_to_iri("https://example.com/%C3%28"),
            "https://example.com/%C3%28",
        )

    def test_round_trip(self):
        iri = "https://example.com/日本語?q=café"
        self.assertEqual(mod.uri_to_iri(mod.iri_to_uri(iri)), iri)

    def test_ucschar_iprivate_boundaries(self):
        self.assertTrue(mod.is_ucschar(0xA0))
        self.assertTrue(mod.is_ucschar(0xD7FF))
        self.assertFalse(mod.is_ucschar(0xE000))  # iprivate instead
        self.assertTrue(mod.is_iprivate(0xE000))
        self.assertTrue(mod.is_iprivate(0xF8FF))
        self.assertFalse(mod.is_ucschar(0xFFFE))
        self.assertTrue(mod.is_ucschar(0x1FFFD))
        self.assertFalse(mod.is_ucschar(0x1FFFE))


if __name__ == "__main__":
    unittest.main()
