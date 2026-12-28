import sys, unittest

sys.path.insert(0, "scripts")
from wcag_cell_width_guard import validate, GOOD


class T(unittest.TestCase):
    def test_combining_zero(self):
        r = dict(GOOD)
        r["combining_width"] = 1
        self.assertIn("combining_zero", validate(r))

    def test_zwj_sequence_single(self):
        r = dict(GOOD)
        r["zwj_emoji_cells"] = 4
        self.assertIn("zwj_sequence_single", validate(r))

    def test_wide_two(self):
        r = dict(GOOD)
        r["wide_char_cells"] = 1
        self.assertIn("wide_two", validate(r))

    def test_bidi_isolated(self):
        r = dict(GOOD)
        r["bidi_isolated"] = False
        self.assertIn("bidi_isolated", validate(r))

    def test_trojan_rejected(self):
        r = dict(GOOD)
        r["trojan_source_rejected"] = False
        self.assertIn("trojan_rejected", validate(r))

    def test_contrast_aa(self):
        r = dict(GOOD)
        r["contrast_ratio"] = 2.0
        self.assertIn("contrast_aa", validate(r))

    def test_grapheme_counted(self):
        r = dict(GOOD)
        r["grapheme_clusters"] = False
        self.assertIn("grapheme_counted", validate(r))

    def test_tab_expanded(self):
        r = dict(GOOD)
        r["tab_width"] = 0
        self.assertIn("tab_expanded", validate(r))


if __name__ == "__main__":
    unittest.main()
