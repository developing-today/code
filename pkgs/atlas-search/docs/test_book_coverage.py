"""Oracle: independently specified registrations and a typed JSON defaults object."""

import unittest

from check_book_coverage import check_defaults, check_modules


class CoverageTests(unittest.TestCase):
    rust = "pub mod search;\npub mod source_registry;\nmod private;"
    table = "| Module | Job |\n|---|---|\n| `source_registry` | Registry |\n| `search` | Search |"
    defaults = '{"k":10,"raw":false}'
    chapter = '# Protocol\n## Defaults (`query-parameters-v1.json`)\n```json\n{"raw":false,"k":10}\n```\n'

    def test_document_order_does_not_affect_coverage(self):
        self.assertEqual(check_modules(self.rust, self.table), 2)
        self.assertEqual(check_defaults(self.defaults, self.chapter), 2)

    def test_module_drift(self):
        for rust, table, diagnostic in [
            (self.rust + "\npub mod added;", self.table, "missing.*added"),
            (self.rust, self.table + "\n| `retired` | Old |", "stale.*retired"),
            (self.rust, self.table + "\n| `search` | Again |", "duplicate"),
            ("", self.table, "empty inventory"),
            (self.rust, "plain text", "empty inventory"),
            (self.rust + "\npub mod inline {}", self.table, "unsupported"),
        ]:
            with self.subTest(diagnostic=diagnostic), self.assertRaisesRegex(ValueError, diagnostic):
                check_modules(rust, table)

    def test_contract_drift(self):
        for old, new, diagnostic in [
            ('"raw":false', '"raw":0', "differing.*raw"),
            ('"k":10', '"k":20', "differing.*k"),
            ('"raw":false,', '', "differing.*raw"),
            ('"k":10', '"k":10,"stale":10', "differing.*stale"),
            ('"k":10', '"k":10,"k":10', "duplicate"),
            ('```json', '```text', "fenced JSON"),
        ]:
            with self.subTest(new=new), self.assertRaisesRegex(ValueError, diagnostic):
                check_defaults(self.defaults, self.chapter.replace(old, new))
