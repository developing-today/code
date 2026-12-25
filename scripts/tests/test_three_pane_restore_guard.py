import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from three_pane_restore_guard import check_restore

WORLDS = {"w1", "w2", "w3"}


def layout(**kw):
    base = {
        "version": 2,
        "focus": "list",
        "panes": {
            "tree": {"world": "w1", "width": 20},
            "list": {"world": "w2", "width": 30},
            "detail": {"world": "w3", "width": 50},
        },
    }
    base.update(kw)
    return base


class RestoreTests(unittest.TestCase):
    def test_valid_restore_ok(self):
        self.assertEqual(check_restore(layout(), WORLDS, 100, 2), [])

    def test_stale_version(self):
        self.assertIn(
            "stale-layout-version:1<2", check_restore(layout(version=1), WORLDS, 100, 2)
        )

    def test_future_version(self):
        self.assertIn(
            "future-layout-version:3>2",
            check_restore(layout(version=3), WORLDS, 100, 2),
        )

    def test_duplicate_world(self):
        lay = layout()
        lay["panes"]["detail"]["world"] = "w1"
        self.assertIn(
            "duplicate-world:w1:tree:detail", check_restore(lay, WORLDS, 100, 2)
        )

    def test_unknown_world(self):
        lay = layout()
        lay["panes"]["tree"]["world"] = "ghost"
        self.assertIn("unknown-world:tree:ghost", check_restore(lay, WORLDS, 100, 2))

    def test_focus_collapsed(self):
        lay = layout()
        lay["panes"]["list"] = {"world": "w2", "width": 0, "collapsed": True}
        lay["panes"]["detail"]["width"] = 80
        self.assertIn("focus-collapsed-pane:list", check_restore(lay, WORLDS, 100, 2))

    def test_width_sum_mismatch(self):
        lay = layout()
        lay["panes"]["detail"]["width"] = 40
        self.assertIn("width-sum-mismatch:90!=100", check_restore(lay, WORLDS, 100, 2))

    def test_missing_and_unknown_pane(self):
        lay = layout()
        del lay["panes"]["detail"]
        lay["panes"]["extra"] = {"world": "w3", "width": 50}
        got = check_restore(lay, WORLDS, 100, 2)
        self.assertIn("missing-pane:detail", got)
        self.assertIn("unknown-pane:extra", got)


if __name__ == "__main__":
    unittest.main()
