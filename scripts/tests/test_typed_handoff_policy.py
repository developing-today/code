import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from typed_handoff_policy import Handoff, HandoffError, plan, resolve_handlers

SEL = {
    "content_type": "date/1",
    "action": "open-draft",
    "fields": {"date": "2026-12-25", "title": "Dinner", "private_note": "s"},
}
CAL = {
    "id": "calendar",
    "surface": "web",
    "content_type": "date/1",
    "actions": ["open-draft"],
    "allowed_fields": ["date", "title"],
}
TERM = {
    "id": "term-cal",
    "surface": "terminal",
    "content_type": "date/1",
    "actions": ["open-draft"],
    "allowed_fields": ["date"],
}


class T(unittest.TestCase):
    def test_zero_handlers_portable_file(self):
        p = plan(SEL, [], 0)
        self.assertEqual(p["kind"], "portable_file")

    def test_one_handler_preview_minimal(self):
        p = plan(SEL, [CAL], 100)
        self.assertEqual(p["preview"]["allowed_fields"], ["date", "title"])
        self.assertEqual(p["preview"]["withheld_fields"], ["private_note"])
        self.assertGreater(p["preview"]["expires_at"], 100)

    def test_two_handlers_explicit_choice(self):
        self.assertEqual(plan(SEL, [CAL, TERM], 0)["kind"], "choose")
        p = plan(SEL, [CAL, TERM], 0, chosen="term-cal")
        self.assertEqual(p["preview"]["destination"], "term-cal")

    def test_commit_once_and_source_retained(self):
        h = Handoff(SEL, CAL, 100)
        payload = h.confirm(110)
        self.assertNotIn("private_note", payload)
        self.assertEqual(h.commit(120), h.commit(130))
        self.assertEqual(h.source_draft["private_note"], "s")

    def test_decline_cancel_revoke(self):
        for verb in ("decline", "cancel"):
            h = Handoff(SEL, CAL, 0)
            getattr(h, verb)()
            with self.assertRaises(HandoffError):
                h.confirm(1)
        h = Handoff(SEL, CAL, 0)
        h.confirm(1)
        h.revoke()
        with self.assertRaises(HandoffError):
            h.commit(2)

    def test_expiry_and_retry(self):
        h = Handoff(SEL, CAL, 0, ttl=10)
        with self.assertRaises(HandoffError):
            h.confirm(11)
        h2 = Handoff(SEL, CAL, 0, ttl=10)
        h2.confirm(5)
        with self.assertRaises(HandoffError):
            h2.commit(11)

    def test_commands_never_cross(self):
        bad = dict(SEL, fields={"command": "rm -rf /"})
        with self.assertRaises(HandoffError):
            resolve_handlers(bad, [CAL])
        unversioned = dict(SEL, content_type="date")
        with self.assertRaises(HandoffError):
            resolve_handlers(unversioned, [CAL])


if __name__ == "__main__":
    unittest.main()
