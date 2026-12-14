"""Regression tests for research-book navigation/rendered checks."""

import importlib.util
import tempfile
import unittest
from pathlib import Path

SPEC = importlib.util.spec_from_file_location(
    "check_research_book", Path(__file__).with_name("check-research-book.py")
)
checker = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(checker)
prose_lines = checker.prose_lines
check = checker.check


class ProseLinesTests(unittest.TestCase):
    def test_fenced_code_is_skipped(self):
        text = "# Title\n\n```\n[bad](missing.md)\n```\nprose\n~~~\ncode\n~~~\nend\n"
        self.assertEqual(
            list(prose_lines(text)),
            [(1, "# Title"), (2, ""), (6, "prose"), (10, "end")],
        )

    def test_non_string_text_fails_closed(self):
        for value in (None, 123, b"# Title\n", ["# Title"], {"a": 1}, True):
            with self.subTest(value=value):
                with self.assertRaisesRegex(ValueError, "prose text must be a string"):
                    list(prose_lines(value))


class CheckTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        root = Path(self.temp.name).resolve()
        self.book = root / "book"
        (self.book / "research").mkdir(parents=True)
        (self.book / "SUMMARY.md").write_text(
            "- [Alpha](research/alpha.md)\n- [Beta](research/beta.md)\n"
        )
        (self.book / "research/alpha.md").write_text(
            "# Alpha\n\n[beta](beta.md) and [data](evidence.txt)\n"
            "```\n[bad](missing.md)\n```\n"
        )
        (self.book / "research/beta.md").write_text("# Beta\n")
        (self.book / "research/evidence.txt").write_text("evidence\n")
        self.rendered = root / "rendered"
        (self.rendered / "research").mkdir(parents=True)
        for name in ("alpha.html", "beta.html", "evidence.txt"):
            (self.rendered / "research" / name).write_text("rendered\n")
        self.original_book = checker.BOOK
        checker.BOOK = self.book
        self.addCleanup(setattr, checker, "BOOK", self.original_book)

    def test_source_only_and_rendered_books_pass(self):
        check(None)
        check(self.rendered)
        check(str(self.rendered))

    def test_missing_rendered_page_is_reported(self):
        (self.rendered / "research/beta.html").unlink()
        with self.assertRaisesRegex(
            SystemExit, r"Rendered book is missing research/beta\.html"
        ):
            check(self.rendered)

    def test_malformed_rendered_path_fails_closed(self):
        for value in (123, [], True, "", b"rendered"):
            with self.subTest(value=value):
                with self.assertRaisesRegex(
                    ValueError, "rendered book path must be"
                ):
                    check(value)

    def test_every_link_destination_form_is_verified(self):
        # Titled, angle-bracket, spaced, nested-text and empty-text
        # destinations render as links, so a missing target in any of
        # those forms must be reported, not skipped (#23660).
        forms = (
            '[x](missing.md "Title")',
            "[x](missing.md 'Title')",
            "[x](missing.md (Title))",
            '[x](<missing.md> "Title")',
            "[x](<my file.md>)",
            "[x]( missing.md )",
            "[a [b]](missing.md)",
            "[](missing.md)",
            "![](missing.png)",
            "[x][r]\n\n   [r]: missing.md",
            "[x][r]\n\n[r]: <my file.md>",
        )
        for form in forms:
            with self.subTest(form=form):
                (self.book / "research/alpha.md").write_text(
                    "# Alpha\n\n" + form + "\n"
                )
                with self.assertRaisesRegex(SystemExit, "missing or out-of-tree"):
                    check(None)

    def test_titled_and_angle_links_to_listed_chapters_pass(self):
        (self.book / "research/alpha.md").write_text(
            '# Alpha\n\n[beta](beta.md "Beta") [data](<evidence.txt>)\n'
            "[again]( beta.md ) [ref][r]\n\n   [r]: beta.md 'Beta'\n"
        )
        check(None)

    def test_multiline_and_html_link_destinations_are_verified(self):
        # Line endings inside an inline link, a definition destination
        # on the next line, and raw HTML href/src all render as links,
        # so a missing target in any of those forms must be reported,
        # not skipped (#23688).
        forms = (
            "[x](\nmissing.md)",
            '[x](missing.md\n"Title")',
            '[x](missing.md "Title\nmore")',
            "[x](missing.md\n)",
            "[x][r]\n\n[r]:\n  missing.md",
            '<a href="missing.md">x</a>',
            "<a href='missing.md'>x</a>",
            '<img src="missing.png">',
            '<A HREF = "missing.md">x</A>',
        )
        for form in forms:
            with self.subTest(form=form):
                (self.book / "research/alpha.md").write_text(
                    "# Alpha\n\n" + form + "\n"
                )
                with self.assertRaisesRegex(SystemExit, "missing or out-of-tree"):
                    check(None)

    def test_multiline_and_html_links_to_listed_chapters_pass(self):
        (self.book / "research/alpha.md").write_text(
            '# Alpha\n\n[beta](\nbeta.md) [again](beta.md\n"Beta")\n'
            '<a href="beta.md">beta</a> [ref][r]\n\n[r]:\n  beta.md\n'
            "```\n[x](\nmissing.md)\n<a href=\"missing.md\">x</a>\n```\n"
            '[not a link](\n\nmissing.md) <a data-href="missing.md">x</a>\n'
        )
        check(None)

    def test_titled_summary_entry_is_recognised(self):
        (self.book / "SUMMARY.md").write_text(
            '- [Alpha](research/alpha.md "Alpha")\n'
            "- [Beta](<research/beta.md>)\n"
        )
        check(None)

    def test_rendered_path_cannot_forge_or_break_diagnostic(self):
        # Boundary (#23992): a newline in --rendered forged extra
        # diagnostic lines; a lone surrogate made the message
        # unencodable when __main__ printed it.
        with self.assertRaises(ValueError) as caught:
            check("/nope\nFORGED ok")
        self.assertNotIn("\nFORGED", str(caught.exception))
        with self.assertRaisesRegex(
            ValueError, "rendered book path must be a non-empty"
        ):
            check("/nope\ud800")

    def test_missing_or_non_utf8_book_files_fail_closed(self):
        # Boundary (#23992): SUMMARY/chapter read_text OSError leaked
        # past the ValueError-only handler as a traceback.
        (self.book / "SUMMARY.md").unlink()
        with self.assertRaisesRegex(ValueError, "SUMMARY.md must be a readable"):
            check(None)
        (self.book / "SUMMARY.md").write_bytes(b"\xff\xfe")
        with self.assertRaisesRegex(ValueError, "SUMMARY.md must be UTF-8"):
            check(None)
        (self.book / "SUMMARY.md").write_text(
            "- [Alpha](research/alpha.md)\n- [Beta](research/beta.md)\n"
        )
        (self.book / "research/beta.md").write_bytes(b"# Beta\n\xff\n")
        with self.assertRaisesRegex(ValueError, "must be UTF-8 encoded"):
            check(None)

    def test_html_href_newline_cannot_forge_error_line(self):
        (self.book / "research/alpha.md").write_text(
            '# Alpha\n\n<a href="missing\nFORGED.md">x</a>\n'
        )
        with self.assertRaises(SystemExit) as caught:
            check(None)
        self.assertNotIn("\nFORGED", str(caught.exception))

    def test_nonexistent_rendered_directory_fails_closed(self):
        with self.assertRaisesRegex(
            ValueError, "rendered book directory does not exist"
        ):
            check(self.rendered / "nope")
        with self.assertRaisesRegex(
            ValueError, "rendered book directory does not exist"
        ):
            check(self.book / "SUMMARY.md")


if __name__ == "__main__":
    unittest.main()
