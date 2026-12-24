import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from sensitivity_ladder_audit import scan_text, scan_tree


class ScanTextTests(unittest.TestCase):
    def test_detects_retired_variants(self):
        hits = scan_text("Sensitivity::Shareable | Sensitivity::LocalOnly")
        self.assertEqual([h[0] for h in hits], ["retired_variant"])
        hits = scan_text("enum S { SecretBearing }")
        self.assertEqual([h[0] for h in hits], ["retired_variant"])

    def test_detects_retired_spellings(self):
        hits = scan_text('serde(rename = "local-only")')
        self.assertEqual([h[0] for h in hits], ["retired_spelling"])
        hits = scan_text('"shareable" | "secret-bearing"')
        self.assertEqual([h[0] for h in hits], ["retired_spelling"])

    def test_personal_only_as_sensitivity_variant(self):
        self.assertEqual(scan_text("let personal = load_personal_notes();"), [])
        hits = scan_text("Sensitivity::Personal => 1")
        self.assertEqual([h[0] for h in hits], ["retired_personal_variant"])

    def test_canonical_ladder_is_clean(self):
        text = "Sensitivity::Public | Sensitivity::Internal\n"
        text += 'Sensitivity::Private | Sensitivity::Sensitive\n"public"'
        self.assertEqual(scan_text(text), [])


class ScanTreeTests(unittest.TestCase):
    def test_skips_doc_book_and_non_code(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            (root / "src").mkdir()
            (root / "src" / "lib.rs").write_text("Sensitivity::Shareable")
            (root / "doc").mkdir()
            (root / "doc" / "x.rs").write_text("Sensitivity::Shareable")
            (root / "book").mkdir()
            (root / "book" / "y.rs").write_text("Sensitivity::Shareable")
            (root / "notes.md").write_text("shareable local-only")
            results = scan_tree(root)
            self.assertEqual(len(results), 1)
            self.assertEqual(results[0][1], "src/lib.rs")


if __name__ == "__main__":
    unittest.main()
