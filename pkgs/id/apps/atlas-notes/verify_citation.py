"""Oracle: exhaustive overlapping substring windows, plus authorization invariants."""

from itertools import product
import unittest

import citation


class CitationTest(unittest.TestCase):
    def setUp(self):
        self.doc = {"source": {"source_id": "note-a", "revision_id": "r1"},
                    "current": True, "provenance_id": "pub-a1", "text": "abc abc"}
        self.record = citation.create(self.doc, {"type": "TextQuoteSelector", "exact": "abc"})

    def test_overlapping_windows(self):
        for n in range(1, 7):
            for letters in product("ab", repeat=n):
                text = "".join(letters)
                for exact, prefix, suffix in product(("a", "ba", "aa", "aba"), ("", "a"), ("", "b")):
                    hits = [i for i in range(n) if text[i:i + len(exact)] == exact
                            and text[:i].endswith(prefix) and text[i + len(exact):].startswith(suffix)]
                    result = citation._locate(text, {"exact": exact, "prefix": prefix, "suffix": suffix})
                    self.assertEqual(result["kind"], ("missing", "matched", "ambiguous")[min(2, len(hits))])
                    if len(hits) == 1:
                        self.assertEqual((result["start"], result["end"]), (hits[0], hits[0] + len(exact)))

    def test_hidden_changed_retired_and_wrong_identity_share_one_failure(self):
        for docs in ([], [self.doc, self.doc], [{**self.doc, "text": "abc ***"}],
                     [{**self.doc, "current": False}], [{**self.doc, "provenance_id": "other"}],
                     [{**self.doc, "source": {"source_id": "note-b", "revision_id": "r1"}}]):
            self.assertEqual(citation.resolve(docs, self.record), {"kind": "unavailable"})
        selector = {**self.record["selector"], "exact": "ABC"}
        self.assertEqual(citation.resolve([self.doc], {**self.record, "selector": selector}), {"kind": "missing"})

    def test_closed_schema(self):
        for bad in ({"session": "secret"}, {"token": "receipt"}, {"sha256": "bad"},
                    {"selector": {"type": "TextQuoteSelector", "exact": ""}},
                    {"selector": {**self.record["selector"], "receipt": "bad"}},
                    {"source": {**self.record["source"], "account": "reader-a"}}):
            with self.assertRaises(ValueError):
                citation.resolve([self.doc], {**self.record, **bad})


if __name__ == "__main__":
    unittest.main()
