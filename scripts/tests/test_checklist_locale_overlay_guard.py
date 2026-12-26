import sys, unittest

sys.path.insert(0, "scripts")
from checklist_locale_overlay_guard import (
    ChecklistLocaleOverlayGuardSlice,
    validate,
    _sound,
)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([_sound()]), [])

    def test_missing_stable_message_ids(self):
        self.assertTrue(
            any(
                "stable message IDs required" in x
                for x in validate(
                    [
                        ChecklistLocaleOverlayGuardSlice(
                            "x",
                            stable_message_ids=False,
                            overlay_versioned=True,
                            overlay_explicit=True,
                            web_surface=True,
                            terminal_surface=True,
                            two_locales=True,
                            fallback_declared=True,
                            publisher_provenance=True,
                        )
                    ]
                )
            )
        )

    def test_missing_overlay_versioned(self):
        self.assertTrue(
            any(
                "community overlay must be vers" in x
                for x in validate(
                    [
                        ChecklistLocaleOverlayGuardSlice(
                            "x",
                            stable_message_ids=True,
                            overlay_versioned=False,
                            overlay_explicit=True,
                            web_surface=True,
                            terminal_surface=True,
                            two_locales=True,
                            fallback_declared=True,
                            publisher_provenance=True,
                        )
                    ]
                )
            )
        )

    def test_missing_overlay_explicit(self):
        self.assertTrue(
            any(
                "community overlay only when ex" in x
                for x in validate(
                    [
                        ChecklistLocaleOverlayGuardSlice(
                            "x",
                            stable_message_ids=True,
                            overlay_versioned=True,
                            overlay_explicit=False,
                            web_surface=True,
                            terminal_surface=True,
                            two_locales=True,
                            fallback_declared=True,
                            publisher_provenance=True,
                        )
                    ]
                )
            )
        )

    def test_missing_web_surface(self):
        self.assertTrue(
            any(
                "web surface must render select" in x
                for x in validate(
                    [
                        ChecklistLocaleOverlayGuardSlice(
                            "x",
                            stable_message_ids=True,
                            overlay_versioned=True,
                            overlay_explicit=True,
                            web_surface=False,
                            terminal_surface=True,
                            two_locales=True,
                            fallback_declared=True,
                            publisher_provenance=True,
                        )
                    ]
                )
            )
        )

    def test_missing_terminal_surface(self):
        self.assertTrue(
            any(
                "terminal surface must render s" in x
                for x in validate(
                    [
                        ChecklistLocaleOverlayGuardSlice(
                            "x",
                            stable_message_ids=True,
                            overlay_versioned=True,
                            overlay_explicit=True,
                            web_surface=True,
                            terminal_surface=False,
                            two_locales=True,
                            fallback_declared=True,
                            publisher_provenance=True,
                        )
                    ]
                )
            )
        )

    def test_missing_two_locales(self):
        self.assertTrue(
            any(
                "first slice needs two locales" in x
                for x in validate(
                    [
                        ChecklistLocaleOverlayGuardSlice(
                            "x",
                            stable_message_ids=True,
                            overlay_versioned=True,
                            overlay_explicit=True,
                            web_surface=True,
                            terminal_surface=True,
                            two_locales=False,
                            fallback_declared=True,
                            publisher_provenance=True,
                        )
                    ]
                )
            )
        )

    def test_duplicate(self):
        self.assertTrue(validate([_sound(), _sound()]))


if __name__ == "__main__":
    unittest.main()
