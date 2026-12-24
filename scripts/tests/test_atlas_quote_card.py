import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from atlas_quote_card import QuoteError, QuoteHandoff, export_card, reveal

def make(**kw):
    args = dict(reader="r1", publication="pub", revision="v1",
                text="short passage", context="ctx", matches=1,
                now=0, ttl=100)
    args.update(kw)
    return QuoteHandoff(**args)

class T(unittest.TestCase):
    def test_ambiguous_match_refused(self):
        with self.assertRaises(QuoteError):
            make(matches=2)
        with self.assertRaises(QuoteError):
            make(matches=0)
    def test_cancel_creates_no_card(self):
        h = make(); self.assertIsNone(h.cancel())
        with self.assertRaises(QuoteError):
            h.grant_and_commit("h1", "q?", 1, {})
    def test_expired_preview_creates_no_card(self):
        store = {}
        with self.assertRaises(QuoteError):
            make().grant_and_commit("h1", "q?", 10_000, store)
        self.assertEqual(store, {})
    def test_reference_only_never_persists_text(self):
        card = make().grant_and_commit("h1", "q?", 1, {})
        self.assertNotIn("excerpt", card)
        self.assertNotIn("short passage", str(export_card(card)))
        self.assertEqual(card["mode"], "reference-only")
    def test_commit_once_retry_same_card(self):
        store = {}
        card = make().grant_and_commit("h1", "q?", 1, store)
        again = make().grant_and_commit("h1", "other?", 2, store)
        self.assertIs(card, again)
    def test_retain_needs_separate_choice(self):
        with self.assertRaises(QuoteError):
            make(retain_excerpt=True)
        card = make(retain_excerpt=True, retain_confirmed=True) \
            .grant_and_commit("h1", "q?", 1, {})
        out = reveal(card, reader="anyone", current_revision="v9",
                     revoked=True)
        self.assertTrue(out["available"])  # local disclosure
        self.assertIn("disclosure", out)
    def test_revocation_and_revision_recheck(self):
        card = make().grant_and_commit("h1", "q?", 1, {})
        card["grade"] = "good"
        for kw in (dict(reader="r2", current_revision="v1"),
                   dict(reader="r1", current_revision="v2"),
                   dict(reader="r1", current_revision="v1",
                        revoked=True)):
            out = reveal(card, **kw)
            self.assertFalse(out["available"])
            self.assertEqual(out["grade"], "good")
            self.assertEqual(out["question"], "q?")
        self.assertTrue(reveal(card, reader="r1",
                               current_revision="v1")["available"])

if __name__ == "__main__":
    unittest.main()
