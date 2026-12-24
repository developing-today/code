import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import l10n_bundle as lb  # noqa: E402

SOURCE = {"greet": "Hello { $name }", "bye": "Bye", "items": "{count} items"}


class L10nBundleTest(unittest.TestCase):
    def test_validate_bundle_accepts_bcp47_and_formats(self):
        b = lb.Bundle("app:demo", "zh-Hant-TW", "mf2", {"bye": "再見"})
        self.assertIs(lb.validate_bundle(b), b)

    def test_validate_bundle_refuses_bad_locale_format_empty(self):
        for bad in (lb.Bundle("a", "FR_fr", "ftl", {"bye": "x"}),
                    lb.Bundle("a", "fr", "po", {"bye": "x"}),
                    lb.Bundle("a", "fr", "ftl", {}),
                    lb.Bundle("", "fr", "ftl", {"bye": "x"})):
            with self.assertRaises(lb.L10nError):
                lb.validate_bundle(bad)

    def test_placeholder_parity(self):
        ok = lb.Bundle("a", "fr", "ftl", {"greet": "Bonjour { $name }"})
        self.assertTrue(lb.check_placeholder_parity(SOURCE, ok))
        dropped = lb.Bundle("a", "fr", "ftl", {"greet": "Bonjour"})
        with self.assertRaises(lb.L10nError):
            lb.check_placeholder_parity(SOURCE, dropped)

    def test_unknown_message_refused(self):
        bad = lb.Bundle("a", "fr", "ftl", {"smuggled": "x"})
        with self.assertRaises(lb.L10nError):
            lb.check_placeholder_parity(SOURCE, bad)

    def test_fallback_chain_truncates(self):
        self.assertEqual(lb.locale_fallback_chain("zh-Hant-TW"),
                         ("zh-Hant-TW", "zh-Hant", "zh"))
        self.assertEqual(lb.locale_fallback_chain("fr"), ("fr",))

    def test_resolve_attributes_per_message(self):
        fr = lb.Bundle("a", "fr", "ftl", {"greet": "Bonjour { $name }"})
        fr_ca = lb.Bundle("a", "fr-CA", "ftl", {"bye": "Salut"})
        out = lb.resolve(SOURCE, [fr, fr_ca], "fr-CA")
        self.assertEqual(out["greet"], ("Bonjour { $name }", "fr"))
        self.assertEqual(out["bye"], ("Salut", "fr-CA"))
        self.assertEqual(out["items"], ("{count} items", "source"))

    def test_resolve_reader_order_within_locale(self):
        first = lb.Bundle("a", "fr", "ftl", {"bye": "Premier"})
        second = lb.Bundle("a", "fr", "ftl", {"bye": "Second"})
        out = lb.resolve(SOURCE, [first, second], "fr")
        self.assertEqual(out["bye"], ("Premier", "fr"))


if __name__ == "__main__":
    unittest.main()
