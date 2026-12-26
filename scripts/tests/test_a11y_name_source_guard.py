import sys, unittest

sys.path.insert(0, "scripts")
from a11y_name_source_guard import audit, resolve_name, visible


class T(unittest.TestCase):
    def test_labelledby_wins(self):
        els = [
            {
                "id": "b",
                "interactive": True,
                "aria_labelledby": ["l"],
                "aria_label": "X",
            },
            {"id": "l", "text": "Open"},
        ]
        self.assertEqual(audit(els), [])
        self.assertEqual(resolve_name(els[0], {"l": [els[1]]})[0], "Open")

    def test_empty_labelledby_falls_through(self):
        els = [
            {
                "id": "b",
                "interactive": True,
                "aria_labelledby": ["l"],
                "aria_label": "Save",
            },
            {"id": "l", "text": "\u202e\u200b"},
        ]
        name, src, f = resolve_name(els[0], {"l": [els[1]]})
        self.assertEqual((name, src), ("Save", "aria-label"))
        self.assertTrue(any("fallthrough" in x for x in f))

    def test_missing_target(self):
        f = audit(
            [
                {
                    "id": "b",
                    "interactive": True,
                    "aria_labelledby": ["nope"],
                    "text": "Go",
                }
            ]
        )
        self.assertTrue(any("missing-labelledby" in x for x in f))

    def test_duplicate_id(self):
        f = audit([{"id": "x", "text": "a"}, {"id": "x", "text": "b"}])
        self.assertTrue(any("duplicate-id" in x for x in f))

    def test_unnamed(self):
        f = audit([{"id": "b", "interactive": True, "aria_label": "  "}])
        self.assertTrue(any("unnamed-interactive" in x for x in f))

    def test_title_only(self):
        name, src, f = resolve_name({"title": "Hint"}, {})
        self.assertEqual(src, "title")
        self.assertTrue(any("title-only" in x for x in f))

    def test_visible_strips_bidi(self):
        self.assertEqual(visible("\u202eSave\u2066  now"), "Save now")

    def test_native_text(self):
        self.assertEqual(resolve_name({"text": "Submit"}, {}), ("Submit", "native", []))


if __name__ == "__main__":
    unittest.main()
