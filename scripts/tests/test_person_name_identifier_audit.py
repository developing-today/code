import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from person_name_identifier_audit import scan_text, scan_tree


class ScanTextTests(unittest.TestCase):
    def test_detects_field_and_reason_names(self):
        hits = scan_text("needs_drew: bool, reason: drew_decision")
        self.assertEqual([h[0] for h in hits], ["needs_drew", "drew_decision"])

    def test_detects_cli_and_label_spellings(self):
        hits = scan_text('identity = "drew-cli"; label = "Needs-drew payload"')
        self.assertEqual([h[0] for h in hits], ["drew_cli", "needs_drew_label"])

    def test_detects_quoted_runtime_strings(self):
        hits = scan_text('status = "awaiting drew"; kind = "drew"')
        self.assertEqual([h[0] for h in hits], ["awaiting_drew", "quoted_drew"])

    def test_ordinary_words_are_clean(self):
        self.assertEqual(scan_text("withdrew the request; drew a card"), [])
        self.assertEqual(scan_text('kind = "user"; needs_decision = true'), [])


class ScanTreeTests(unittest.TestCase):
    def test_skips_doc_and_book(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            (root / "src").mkdir()
            (root / "src" / "lib.rs").write_text("needs_drew: bool")
            (root / "doc").mkdir()
            (root / "doc" / "x.rs").write_text("needs_drew: bool")
            (root / "book").mkdir()
            (root / "book" / "y.toml").write_text('kind = "drew"')
            results = scan_tree(root)
            self.assertEqual(len(results), 1)
            self.assertEqual(results[0][1], "src/lib.rs")


if __name__ == "__main__":
    unittest.main()
