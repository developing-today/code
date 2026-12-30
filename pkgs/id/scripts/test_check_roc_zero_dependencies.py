import tempfile
import unittest
from pathlib import Path

from check_roc_zero_dependencies import check


class HeaderChecks(unittest.TestCase):
    def run_headers(self, entries):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for name, text in entries.items():
                folder = root / name
                folder.mkdir()
                (folder / "package.roc").write_text(text, encoding="utf-8")
            return check(root)

    def test_multiline_and_commented_empty_headers_with_unclaimed_peer(self):
        count, findings = self.run_headers({
            "pure": "## Pure, zero-dependency sample.\npackage [A,\n B]\n{ \n # No externals\n}\n",
            "normal": "## Standard-dependent.\npackage [App] { pf: \"../platform\" }",
        })
        self.assertEqual((count, findings), (1, []))

    def test_aliases_and_package_named(self):
        count, findings = self.run_headers({
            "sample": "## Zero-dependency sample.\npackage [App]\n{ pf: \"../platform\", ext: \"../other\" }\n",
        })
        self.assertEqual(count, 1)
        self.assertEqual(findings, ["sample/package.roc: zero-dependency claim declares package aliases: ext, pf"])

    def test_invalid_claim_cannot_silently_pass(self):
        count, findings = self.run_headers({"sample": "## Pure, zero-dependency.\nmodule [App]\n"})
        self.assertEqual(count, 1)
        self.assertIn("verifiably empty", findings[0])

    def test_missing_package_inventory_is_not_green(self):
        self.assertEqual(self.run_headers({}), (0, ["no explicitly zero-dependency Roc package headers found"]))

    def test_text_after_header_cannot_mark_a_package(self):
        count, findings = self.run_headers({
            "sample": "package [App] { pf: \"../platform\" }\n## Pure, zero-dependency note about another package.\n",
        })
        self.assertEqual(count, 0)
        self.assertTrue(findings)


if __name__ == "__main__":
    unittest.main()
