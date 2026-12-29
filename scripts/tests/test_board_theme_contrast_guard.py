import copy, os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import board_theme_contrast_guard as g


class T(unittest.TestCase):
    def base(self):
        return copy.deepcopy(g.GOOD)

    def test_good(self):
        self.assertEqual(g.validate(self.base()), [])

    def test_low_contrast(self):
        r = self.base()
        r["text_contrast"] = 2.0
        self.assertTrue(any("text contrast" in x for x in g.validate(r)), g.validate(r))

    def test_contrast_edge(self):
        r = self.base()
        r["text_contrast"] = 4.5
        self.assertEqual(g.validate(r), [])

    def test_low_large(self):
        r = self.base()
        r["large_text_contrast"] = 2.9
        self.assertTrue(any("large-text" in x for x in g.validate(r)), g.validate(r))

    def test_colour_only(self):
        r = self.base()
        r["non_colour_cue"] = False
        self.assertTrue(any("colour-only" in x for x in g.validate(r)), g.validate(r))

    def test_implicit_foreign(self):
        r = self.base()
        r["foreign_theme_mode"] = None
        self.assertTrue(
            any("foreign theme mode" in x for x in g.validate(r)), g.validate(r)
        )

    def test_legacy_not_honor(self):
        r = self.base()
        r["legacy_default"] = "ignore"
        self.assertTrue(any("legacy decode" in x for x in g.validate(r)), g.validate(r))

    def test_lossy_round_trip(self):
        r = self.base()
        r["round_trip_lossless"] = False
        self.assertTrue(any("round-trip" in x for x in g.validate(r)), g.validate(r))


if __name__ == "__main__":
    unittest.main()
