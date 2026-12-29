import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bcp47_tag import canonicalize, parse


class Bcp47TagTests(unittest.TestCase):
    def test_case_normalization(self):
        self.assertEqual(canonicalize("EN-us"), "en-US")
        self.assertEqual(canonicalize("zh-HANT-tw"), "zh-Hant-TW")
        self.assertEqual(canonicalize("SR-latn-rs"), "sr-Latn-RS")

    def test_numeric_region(self):
        self.assertEqual(canonicalize("es-419"), "es-419")

    def test_variant_and_extension(self):
        self.assertEqual(canonicalize("de-DE-1901"), "de-DE-1901")
        self.assertEqual(canonicalize("en-US-u-CA-buddhist"), "en-US-u-ca-buddhist")

    def test_private_use(self):
        self.assertEqual(canonicalize("x-Private-Thing"), "x-private-thing")
        self.assertEqual(canonicalize("en-US-x-twain"), "en-US-x-twain")

    def test_grandfathered_preferred(self):
        self.assertEqual(canonicalize("i-klingon"), "tlh")
        self.assertEqual(canonicalize("zh-min-nan"), "nan")

    def test_irregular_grandfathered_refused(self):
        with self.assertRaises(ValueError):
            canonicalize("i-default")

    def test_malformed_refused(self):
        for bad in [
            "",
            "e",
            "en--US",
            "en-abcdefghi",
            "123",
            "en-u",
            "de-DE-1901-1901",
            "en-a-aa-a-bb",
        ]:
            with self.assertRaises(ValueError, msg=bad):
                canonicalize(bad)

    def test_valid_mode_registry(self):
        self.assertEqual(canonicalize("en-US", mode="valid"), "en-US")
        with self.assertRaises(ValueError):
            canonicalize("xx-YY", mode="valid")
        # Well-formed mode accepts the same tag structurally.
        self.assertEqual(canonicalize("xx-YY"), "xx-YY")

    def test_parse_fields(self):
        tag = parse("zh-Hant-TW")
        self.assertEqual((tag.language, tag.script, tag.region), ("zh", "Hant", "TW"))


if __name__ == "__main__":
    unittest.main()
