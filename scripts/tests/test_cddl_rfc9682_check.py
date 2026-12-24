import sys, unittest

sys.path.insert(0, "scripts")
from cddl_rfc9682_check import check, check_escapes, extensions_used


class T(unittest.TestCase):
    def test_empty_model_legal(self):
        self.assertEqual(check("empty = {}\nunit = ()"), [])

    def test_named_tag_legal(self):
        self.assertEqual(check("thing = #6.uuid(bstr)"), [])

    def test_literal_tag_legal(self):
        self.assertEqual(check("when = #6.1(number)"), [])

    def test_bad_tag_rejected(self):
        self.assertTrue(check("x = #6.(int)"))

    def test_wrong_major_rejected(self):
        self.assertTrue(any("major type" in m for _, m in check("x = #5.1(int)")))

    def test_empty_rule_body_rejected(self):
        self.assertTrue(
            any("empty body" in m for _, m in check("thing =\nother = int"))
        )

    def test_unified_escapes(self):
        self.assertEqual(check_escapes(r'"a\u{1F600}\x41\n"'), [])
        self.assertTrue(check_escapes(r'"\q"'))
        self.assertTrue(check_escapes(r'"\u{110000}"'))

    def test_extensions_used(self):
        doc = 'empty = {}\nthing = #6.uuid(bstr)\nflag = #7.true\ns = "a\\u{41}"'
        self.assertTrue(all(extensions_used(doc).values()))


if __name__ == "__main__":
    unittest.main()
