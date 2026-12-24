import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from three_pane_focus_guard import PANES, check_layout, cycle, visible_panes


class T(unittest.TestCase):
    def test_tab_visits_all_and_wraps(self):
        seen, f = [], "tree"
        for _ in PANES:
            seen.append(f)
            f = cycle(f, "tab")
        self.assertEqual(seen, list(PANES))
        self.assertEqual(f, "tree")

    def test_backtab_inverse(self):
        for p in PANES:
            self.assertEqual(cycle(cycle(p, "tab"), "backtab"), p)

    def test_narrow_shows_focus_only(self):
        for p in PANES:
            self.assertEqual(visible_panes(40, p), (p,))

    def test_wide_shows_all(self):
        self.assertEqual(visible_panes(72, "list"), PANES)

    def test_unknown_pane_rejected(self):
        with self.assertRaises(ValueError):
            visible_panes(90, "sidebar")

    def test_wide_layout_clean(self):
        self.assertEqual(
            check_layout(90, "list", {"tree": 24, "list": 33, "detail": 33}), []
        )

    def test_narrow_pane_named(self):
        f = check_layout(90, "list", {"tree": 10, "list": 40, "detail": 40})
        self.assertIn("pane-too-narrow:tree:10", f)

    def test_widths_exceed_and_mismatch(self):
        f = check_layout(40, "detail", {"tree": 50})
        self.assertIn("widths-exceed-terminal:50>40", f)
        self.assertTrue(any(x.startswith("drawn-panes-mismatch") for x in f))


if __name__ == "__main__":
    unittest.main()
