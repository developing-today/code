import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import tui_input_keymap_guard as guard


GOOD = {
    "actions": [
        {"name": "quit", "keys": ["q", "ctrl-c"], "context": "global"},
        {"name": "search", "keys": ["/"], "context": "selector"},
        {"name": "send", "keys": ["enter"], "context": "chat"},
    ],
    "focus_visible": True,
    "has_overlays": True,
    "overlay_escape": True,
    "resize_redraw": True,
    "keymap_help": True,
}


class GuardTest(unittest.TestCase):
    def test_good_clean(self):
        r = copy.deepcopy(GOOD)
        self.assertEqual(guard.validate(r), [])

    def test_mouse_only(self):
        r = copy.deepcopy(GOOD)
        r["actions"][1]["mouse_only"] = True
        self.assertTrue(guard.validate(r))

    def test_unbound(self):
        r = copy.deepcopy(GOOD)
        r["actions"][1]["keys"] = []
        self.assertTrue(guard.validate(r))

    def test_collision(self):
        r = copy.deepcopy(GOOD)
        r["actions"].append({"name": "quit2", "keys": ["q"], "context": "global"})
        self.assertTrue(guard.validate(r))

    def test_same_key_other_context_ok(self):
        r = copy.deepcopy(GOOD)
        r["actions"].append({"name": "find", "keys": ["/"], "context": "chat"})
        self.assertEqual(guard.validate(r), [])
        return

    def test_reserved(self):
        r = copy.deepcopy(GOOD)
        r["actions"][1]["keys"] = ["ctrl-c"]
        self.assertTrue(guard.validate(r))

    def test_focus_hidden(self):
        r = copy.deepcopy(GOOD)
        r["focus_visible"] = False
        self.assertTrue(guard.validate(r))

    def test_no_escape_resize_help(self):
        r = copy.deepcopy(GOOD)
        r["overlay_escape"] = False
        r["resize_redraw"] = False
        r["keymap_help"] = False
        self.assertTrue(guard.validate(r))


if __name__ == "__main__":
    unittest.main()
