import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import unittest
from id_ui_dsl import *


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(
            validate({"kind": "column", "children": [{"kind": "text", "value": "x"}]}),
            [],
        )

    def test_closed_kind(self):
        self.assertTrue(validate({"kind": "marquee"}))

    def test_leaf_children(self):
        self.assertTrue(
            validate(
                {
                    "kind": "text",
                    "value": "x",
                    "children": [{"kind": "text", "value": "y"}],
                }
            )
        )

    def test_button_msg(self):
        self.assertTrue(validate({"kind": "button"}))

    def test_asset(self):
        self.assertTrue(
            validate({"kind": "image", "asset": {"type": "video", "id": "a"}})
        )
        self.assertEqual(
            validate({"kind": "image", "asset": {"type": "image", "id": "a"}}), []
        )

    def test_flex(self):
        self.assertTrue(validate({"kind": "spacer", "flex": -1}))

    def test_degrade(self):
        out = degrade(
            {"kind": "column", "children": [{"kind": "image", "alt": "cat"}]},
            "terminal",
        )
        self.assertEqual(out["children"][0]["value"], "cat")
        with self.assertRaises(ValueError):
            degrade({"kind": "text", "value": "x"}, "watch")


if __name__ == "__main__":
    unittest.main()
