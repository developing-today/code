import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import graph_keyset_cursor as kc  # noqa: E402

KEY = b"lane-fm-test-key"
ARGS = dict(query_digest="q1", snapshot_anchor="s1", policy_epoch=3,
            cap_scope_hash="c1")


def issue(**over):
    return kc.issue_cursor(last_sort_key="k9", last_assertion_id="a9",
                           key=KEY, **{**ARGS, **over})


class GraphKeysetCursorTest(unittest.TestCase):
    def test_round_trip_resume(self):
        self.assertEqual(kc.resume_cursor(issue(), key=KEY, **ARGS),
                         ("k9", "a9"))

    def test_tampered_cursor_refused(self):
        token = issue()
        flipped = token[:-2] + ("AA" if not token.endswith("AA") else "BB")
        with self.assertRaises(kc.CursorRefusal):
            kc.resume_cursor(flipped, key=KEY, **ARGS)
        with self.assertRaises(kc.CursorRefusal):
            kc.resume_cursor("not-a-cursor", key=KEY, **ARGS)
        with self.assertRaises(kc.CursorRefusal):
            kc.resume_cursor(token, key=b"other-key", **ARGS)

    def test_authority_mismatches_named(self):
        token = issue()
        for field, value in (("query_digest", "q2"),
                             ("snapshot_anchor", "s2"),
                             ("policy_epoch", 4),
                             ("cap_scope_hash", "c2")):
            with self.assertRaises(kc.CursorRefusal, msg=field):
                kc.resume_cursor(token, key=KEY, **{**ARGS, field: value})

    def test_issue_validates_fields(self):
        with self.assertRaises(kc.CursorRefusal):
            issue(query_digest="")
        with self.assertRaises(kc.CursorRefusal):
            issue(policy_epoch=-1)

    def test_page_after_slices_and_exhausts(self):
        rows = [{"sort_key": f"k{i}", "assertion_id": f"a{i}"}
                for i in range(5)]
        page, last = kc.page_after(rows, after=None, page_size=2)
        self.assertEqual([r["sort_key"] for r in page], ["k0", "k1"])
        page, last = kc.page_after(rows, after=last, page_size=2)
        self.assertEqual([r["sort_key"] for r in page], ["k2", "k3"])
        page, last = kc.page_after(rows, after=last, page_size=2)
        self.assertEqual([r["sort_key"] for r in page], ["k4"])
        self.assertIsNone(last)

    def test_page_after_tie_breaks_on_assertion_id(self):
        rows = [{"sort_key": "k", "assertion_id": a} for a in ("a1", "a2", "a3")]
        page, last = kc.page_after(rows, after=("k", "a1"), page_size=1)
        self.assertEqual(page[0]["assertion_id"], "a2")
        self.assertEqual(last, ("k", "a2"))

    def test_page_after_rejects_unsorted_or_duplicate_rows(self):
        rows = [{"sort_key": "k2", "assertion_id": "a2"},
                {"sort_key": "k1", "assertion_id": "a1"}]
        with self.assertRaises(kc.CursorRefusal):
            kc.page_after(rows, after=None, page_size=1)
        dup = [{"sort_key": "k", "assertion_id": "a"}] * 2
        with self.assertRaises(kc.CursorRefusal):
            kc.page_after(dup, after=None, page_size=1)
        with self.assertRaises(kc.CursorRefusal):
            kc.page_after([], after=None, page_size=0)


if __name__ == "__main__":
    unittest.main()
