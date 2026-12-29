import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from multi_touch_gesture import GestureSubset, main, refusal_detail


class T(unittest.TestCase):
    def test_first_contact_accepted(self):
        self.assertEqual(GestureSubset().press(1, at=1), (True, None))

    def test_second_contact_deferred(self):
        g = GestureSubset()
        g.press(1, at=1)
        self.assertEqual(g.press(2, at=2), (False, "multi_touch_deferred"))

    def test_pinch_and_hover_named(self):
        g = GestureSubset()
        self.assertEqual(g.press(1, kind="pinch"), (False, "pinch_deferred"))
        self.assertEqual(
            g.press(1, kind="stylus_hover"), (False, "stylus_hover_excluded")
        )

    def test_release_frees_slot(self):
        g = GestureSubset()
        g.press(1, at=1)
        self.assertEqual(g.lift(1, at=2), (True, "released"))
        self.assertEqual(g.press(2, at=3), (True, None))

    def test_stale_lift_reused_id_ignored(self):
        g = GestureSubset()
        g.press(1, at=10)
        self.assertEqual(g.lift(1, at=5), (False, "stale-lift-reused-id"))
        self.assertIsNotNone(g.active)

    def test_unknown_and_cancel(self):
        g = GestureSubset()
        g.press(1, at=1)
        self.assertEqual(g.lift(9, at=2), (False, "unknown-pointer"))
        self.assertTrue(g.cancel())
        self.assertFalse(g.cancel())

    def test_refusal_detail_and_main(self):
        self.assertIn("second", refusal_detail("multi_touch_deferred"))
        with self.assertRaises(ValueError):
            refusal_detail("nope")
        self.assertEqual(main(), 0)


if __name__ == "__main__":
    unittest.main()
