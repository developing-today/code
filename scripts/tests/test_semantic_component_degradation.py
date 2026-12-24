import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from semantic_component_degradation import (
    COMPONENTS,
    PLATFORMS,
    TEXT_ONLY,
    degrade,
    degradation_matrix,
    matrix_findings,
    validate_component,
)


class T(unittest.TestCase):
    def test_matrix_complete_12_by_7(self):
        matrix = degradation_matrix()
        self.assertEqual(len(matrix), 84)
        self.assertEqual(matrix_findings(matrix), ())

    def test_text_platforms_always_textual_with_data(self):
        for kind in COMPONENTS:
            for platform in TEXT_ONLY:
                cell = degrade(kind, platform)
                self.assertEqual(cell["representation"], "text")
                self.assertIn("data", cell["preserved"])
                self.assertFalse(cell["silent_drop"])

    def test_loss_is_named_never_silent(self):
        cell = degrade("sparkline", "stdio")
        self.assertIn("data table", cell["form"])
        self.assertIn("chart rendering", cell["lost"])
        cell = degrade("audio-cue", "gopher")
        self.assertIn("sound", cell["lost"])

    def test_native_platforms_full_semantics(self):
        for platform in ("web", "wasm", "kitty-tui"):
            cell = degrade("tree", platform)
            self.assertEqual(cell["representation"], "native")
            self.assertEqual(cell["lost"], ())
            self.assertIn("interaction", cell["preserved"])

    def test_gemini_loses_direct_interaction(self):
        cell = degrade("command-palette", "gemini")
        self.assertEqual(cell["representation"], "gemtext")
        self.assertIn("direct interaction", cell["lost"])

    def test_aria_semantics_mandatory(self):
        self.assertEqual(validate_component("tree", "tree", "Files"), ())
        self.assertTrue(
            any(
                "aria_role_mismatch" in f
                for f in validate_component("tree", "list", "Files")
            )
        )
        self.assertTrue(
            any(
                "accessible_name_required" in f
                for f in validate_component("tree", "tree", " ")
            )
        )

    def test_text_alternative_required_for_visual_kinds(self):
        findings = validate_component("canvas", "img", "Board")
        self.assertTrue(any("text_alternative_required" in f for f in findings))
        self.assertEqual(validate_component("canvas", "img", "Board", "grid rows"), ())
        with self.assertRaises(ValueError):
            degrade("nope", "web")
        with self.assertRaises(ValueError):
            degrade("tree", "nope")


if __name__ == "__main__":
    unittest.main()
