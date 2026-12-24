import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from typed_handoff import Handoff, Handler, Selection, resolve

SEL = Selection("id/date-selection", 1, "calendar.prefill",
                {"date": "2026-12-25", "note_body": "private",
                 "command": "rm -rf /"},
                source_draft="draft-1")
CAL = Handler("h1", "calendar", "id/date-selection", 1,
              "calendar.prefill", ("date",))
CAL2 = Handler("h2", "calendar-alt", "id/date-selection", 1,
               "calendar.prefill", ("date",))


class TypedHandoffTest(unittest.TestCase):
    def test_zero_one_two_handlers(self):
        self.assertEqual(resolve(SEL, []), [])
        self.assertEqual(resolve(SEL, [CAL]), [CAL])
        self.assertEqual(resolve(SEL, [CAL, CAL2]), [CAL, CAL2])
        wrong_version = Handler("h3", "x", "id/date-selection", 2,
                                "calendar.prefill", ("date",))
        self.assertEqual(resolve(SEL, [wrong_version]), [])

    def test_preview_shows_destination_fields_expiry(self):
        preview = Handoff(SEL, CAL, 300).preview()
        self.assertEqual(preview["destination"], "calendar")
        self.assertEqual(preview["allowed_fields"], ["date"])
        self.assertEqual(preview["expires_in_seconds"], 300)

    def test_only_minimal_value_crosses(self):
        h = Handoff(SEL, CAL, 300)
        payload = h.send(now=10, issued_at=0)
        self.assertEqual(payload, {"date": "2026-12-25"})
        self.assertNotIn("note_body", payload)
        self.assertNotIn("command", payload)

    def test_decline_then_retry_source_keeps_draft(self):
        h = Handoff(SEL, CAL, 300)
        h.send(now=10, issued_at=0)
        h.decline()
        self.assertEqual(h.send(now=20, issued_at=0), {"date": "2026-12-25"})
        self.assertEqual(SEL.source_draft, "draft-1")
        self.assertEqual(h.attempts, 2)

    def test_cancel_and_revoke_block_commit(self):
        for end in ("cancel", "revoke"):
            h = Handoff(SEL, CAL, 300)
            h.send(now=10, issued_at=0)
            getattr(h, end)()
            with self.assertRaises(ValueError):
                h.commit("tok")

    def test_destination_commits_at_most_once(self):
        h = Handoff(SEL, CAL, 300)
        h.send(now=10, issued_at=0)
        first = h.commit("tok-1")
        self.assertEqual(h.commit("tok-2"), first)
        self.assertEqual(h.state, "committed")

    def test_missing_handler_offers_portable_file_and_expiry(self):
        h = Handoff(SEL, None, 300)
        self.assertEqual(h.preview()["destination"], "portable-file")
        self.assertIn("id/date-selection", h.portable_file())
        late = Handoff(SEL, CAL, 60)
        with self.assertRaises(ValueError):
            late.send(now=1000, issued_at=0)
        self.assertEqual(late.state, "expired")


if __name__ == "__main__":
    unittest.main()
