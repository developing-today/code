import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from focus_indicator_guard import evaluate

OK = {
    "outline_removed": False,
    "indicator_contrast": 4.5,
    "indicator_thickness_px": 2,
    "max_tabindex": 0,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_outline_removed(self):
        self.assertIn(
            "outline-removed-no-replacement", evaluate(dict(OK, outline_removed=True))
        )

    def test_outline_replaced_ok(self):
        self.assertEqual(
            evaluate(dict(OK, outline_removed=True, replacement_indicator=True)), []
        )

    def test_contrast_unknown(self):
        self.assertIn(
            "indicator-contrast-unknown", evaluate(dict(OK, indicator_contrast=None))
        )

    def test_contrast_low(self):
        self.assertIn(
            "indicator-contrast-below-3-to-1",
            evaluate(dict(OK, indicator_contrast=2.9)),
        )

    def test_thin(self):
        self.assertIn(
            "indicator-thinner-than-2px", evaluate(dict(OK, indicator_thickness_px=1))
        )

    def test_obscured_and_tabindex(self):
        f = evaluate(dict(OK, focused_obscured_by_sticky=True, max_tabindex=3))
        self.assertIn("focused-element-obscured", f)
        self.assertIn("positive-tabindex-reorders-focus", f)

    def test_focus_lost(self):
        self.assertIn(
            "focus-lost-on-rerender", evaluate(dict(OK, focus_lost_on_rerender=True))
        )


if __name__ == "__main__":
    unittest.main()
