import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from three_pane_resize_guard import check_layouts

GOOD = {
    "terminal_width": 120,
    "focused": "detail",
    "widths": {"tree": 30, "list": 40, "detail": 50},
}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check_layouts([GOOD]), [])

    def test_narrow_detail_only(self):
        self.assertEqual(
            check_layouts(
                [
                    {
                        "terminal_width": 30,
                        "focused": "detail",
                        "widths": {"tree": 0, "list": 0, "detail": 30},
                    }
                ]
            ),
            [],
        )

    def test_below_minimum(self):
        r = dict(GOOD, widths={"tree": 10, "list": 40, "detail": 50})
        self.assertIn("pane-below-minimum:w120:tree:10", check_layouts([r]))

    def test_exceeds_terminal(self):
        r = dict(GOOD, widths={"tree": 50, "list": 50, "detail": 50})
        self.assertIn("widths-exceed-terminal:w120:150>120", check_layouts([r]))

    def test_focused_collapsed(self):
        r = {
            "terminal_width": 30,
            "focused": "tree",
            "widths": {"tree": 0, "list": 0, "detail": 30},
        }
        self.assertIn("focused-pane-collapsed:w30:tree", check_layouts([r]))

    def test_collapse_order(self):
        r = {
            "terminal_width": 60,
            "focused": "detail",
            "widths": {"tree": 30, "list": 0, "detail": 30},
        }
        self.assertIn("collapse-order:w60:tree-visible", check_layouts([r]))

    def test_focused_exempt_from_order(self):
        r = {
            "terminal_width": 60,
            "focused": "tree",
            "widths": {"tree": 30, "list": 0, "detail": 30},
        }
        self.assertEqual(check_layouts([r]), [])

    def test_invalid(self):
        self.assertTrue(
            check_layouts([{"terminal_width": 0, "focused": "detail", "widths": {}}])
        )
        self.assertIn(
            "focused-unknown:w120:side", check_layouts([dict(GOOD, focused="side")])
        )


if __name__ == "__main__":
    unittest.main()
