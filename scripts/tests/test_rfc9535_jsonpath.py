import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import rfc9535_jsonpath as jp  # noqa: E402

DOC = {
    "store": {
        "book": [
            {"title": "A", "price": 8.95, "tags": ["x", "y"]},
            {"title": "B", "price": 12.99},
            {"title": "Café", "price": 8.95, "isbn": "0-1"},
        ],
        "bicycle": {"color": "red", "price": 399},
    },
    "expensive": 10,
}


class JsonPathTest(unittest.TestCase):
    def test_child_index_wildcard(self):
        self.assertEqual(jp.values(DOC, "$.store.book[0].title"), ["A"])
        self.assertEqual(jp.values(DOC, "$.store.book[-1].title"), ["Café"])
        self.assertEqual(jp.values(DOC, "$.store.*.price"), [399])
        self.assertEqual(jp.values(DOC, "$['store']['bicycle']['color']"),
                         ["red"])

    def test_recursive_descent_and_normalized_paths(self):
        got = jp.query(DOC, "$..price")
        self.assertEqual([v for v, _ in got], [8.95, 12.99, 8.95, 399])
        self.assertEqual(got[0][1], "$['store']['book'][0]['price']")
        self.assertEqual(got[-1][1], "$['store']['bicycle']['price']")

    def test_slice_and_union(self):
        self.assertEqual(jp.values(DOC, "$.store.book[0:2].title"),
                         ["A", "B"])
        self.assertEqual(jp.values(DOC, "$.store.book[::-1].title"),
                         ["Café", "B", "A"])
        self.assertEqual(
            jp.values(DOC, "$.store.book[0,2].title"), ["A", "Café"])

    def test_unicode_exact_member_comparison(self):
        composed = "café"          # é as one scalar
        decomposed = "café"       # e + combining acute
        doc = {composed: 1, decomposed: 2}
        self.assertEqual(jp.values(doc, f"$['{composed}']"), [1])
        self.assertEqual(jp.values(doc, f"$['{decomposed}']"), [2])
        # Normalized path escapes quotes/backslashes/control chars.
        weird = {"a'b\\c\x01": 3}
        self.assertEqual(jp.query(weird, "$.*")[0][1],
                         "$['a\\'b\\\\c\\u0001']")

    def test_filters_comparison_and_existence(self):
        self.assertEqual(
            jp.values(DOC, "$.store.book[?@.price < 10].title"),
            ["A", "Café"])
        self.assertEqual(
            jp.values(DOC, "$.store.book[?@.isbn].title"), ["Café"])
        self.assertEqual(
            jp.values(DOC, "$.store.book[?@.price <= $.expensive].title"),
            ["A", "Café"])
        self.assertEqual(
            jp.values(DOC, "$.store.book[?!@.isbn && @.price > 10].title"),
            ["B"])

    def test_function_extensions(self):
        self.assertEqual(
            jp.values(DOC, "$.store.book[?length(@.title) == 1].title"),
            ["A", "B"])
        self.assertEqual(
            jp.values(DOC, "$.store.book[?count(@.tags[*]) == 2].title"),
            ["A"])
        self.assertEqual(
            jp.values(DOC, "$.store.book[?match(@.title, 'A|B')].title"),
            ["A", "B"])
        self.assertEqual(
            jp.values(DOC, "$.store.book[?search(@.title, 'af')].title"),
            ["Café"])
        self.assertEqual(
            jp.values(DOC, "$.store.book[?value(@.price) == 12.99].title"),
            ["B"])
        # length() of a number is Nothing; Nothing == Nothing is true.
        self.assertEqual(
            jp.values(DOC, "$.store.book[?length(@.price) == length(@.nope)].title"),
            ["A", "B", "Café"])

    def test_parse_errors(self):
        for bad in ("store.book", "$.store[", "$.store.book[?@.price <]",
                    "$..", "$.store.book[1:2:3:4]"):
            with self.assertRaises(jp.JsonPathError, msg=bad):
                jp.query(DOC, bad)


if __name__ == "__main__":
    unittest.main()
