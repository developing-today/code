import json
from datetime import UTC, datetime
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from selection import (
    ACTION,
    CONTENT_TYPE,
    DateSelection,
    Handler,
    MEETING_PLANNER_HANDLER,
    create_meeting_draft,
    resolve_handler,
)


NOW = datetime(2026, 3, 8, 12, 0, tzinfo=UTC)
FIXTURE = Path(__file__).parents[2] / "contract" / "examples" / "calendar-date-selection.v1.json"


def fixture():
    return json.loads(FIXTURE.read_text())


class SelectionTests(unittest.TestCase):
    def test_fixture_is_minimal_and_resolves_into_dst_day_local_draft(self):
        value = fixture()
        original = json.loads(json.dumps(value))
        resolution, draft = create_meeting_draft(
            value, [MEETING_PLANNER_HANDLER], origin="America/Chicago", now=NOW)

        self.assertEqual(resolution.status, "ready")
        self.assertEqual(draft.selected_date.isoformat(), "2026-03-08")
        self.assertEqual(draft.meeting.start.astimezone(draft.meeting.zones[0]).date().isoformat(), "2026-03-08")
        self.assertEqual(value, original)
        self.assertEqual(set(value), {"version", "content_type", "action", "selection", "expires_at"})
        self.assertEqual(value["selection"], {"date": "2026-03-08"})

    def test_no_handler_offers_portable_selection_without_draft(self):
        resolution, draft = create_meeting_draft(fixture(), [], now=NOW)
        self.assertEqual(resolution.status, "portable")
        self.assertIsNone(draft)

    def test_one_handler_is_selected_and_two_require_explicit_recipient(self):
        one = [MEETING_PLANNER_HANDLER]
        two = one + [Handler("calendar-copy", (CONTENT_TYPE,), (ACTION,))]
        selection = DateSelection.parse(fixture(), now=NOW)

        self.assertEqual(resolve_handler(selection, one).recipient, MEETING_PLANNER_HANDLER)
        unresolved = resolve_handler(selection, two)
        self.assertEqual(unresolved.status, "choose-recipient")
        self.assertIsNone(unresolved.recipient)
        chosen = resolve_handler(selection, two, "calendar-copy")
        self.assertEqual(chosen.recipient.id, "calendar-copy")

    def test_removed_recipient_does_not_fall_back_to_a_different_handler(self):
        value = fixture()
        original = json.loads(json.dumps(value))
        alternative = Handler("calendar-copy", (CONTENT_TYPE,), (ACTION,))
        both = [MEETING_PLANNER_HANDLER, alternative]
        selection = DateSelection.parse(value, now=NOW)
        preview = resolve_handler(selection, both, recipient=MEETING_PLANNER_HANDLER.id)
        self.assertEqual(preview.recipient, MEETING_PLANNER_HANDLER)

        with self.assertRaisesRegex(ValueError, "Choose one of the listed handlers"):
            create_meeting_draft(value, [alternative], recipient=preview.recipient.id, now=NOW)
        self.assertEqual(value, original)

        resolution, draft = create_meeting_draft(
            value, [alternative], recipient=alternative.id, now=NOW)
        self.assertEqual(resolution.recipient, alternative)
        self.assertEqual(draft.recipient, alternative.id)
        self.assertEqual(draft.selected_date, selection.selected_date)
        self.assertEqual(value, original)

    def test_cancel_closes_only_local_draft_and_keeps_source_selection(self):
        value = fixture()
        original = json.loads(json.dumps(value))
        _, draft = create_meeting_draft(value, [MEETING_PLANNER_HANDLER], now=NOW)
        cancelled = draft.cancel()

        self.assertEqual(cancelled.status, "cancelled")
        self.assertEqual(draft.status, "draft")
        self.assertEqual(value, original)

    def test_ready_preview_cannot_create_a_draft_at_expiry(self):
        value = fixture()
        original = json.loads(json.dumps(value))
        selection = DateSelection.parse(value, now=NOW)
        handlers = [MEETING_PLANNER_HANDLER]
        preview = resolve_handler(selection, handlers)
        self.assertEqual(preview.status, "ready")

        with patch("selection.plan") as planner:
            with self.assertRaisesRegex(ValueError, "Selection has expired"):
                create_meeting_draft(
                    value, handlers, recipient=preview.recipient.id, now=selection.expires_at)
            planner.assert_not_called()
        self.assertEqual(value, original)

    def test_unknown_version_extra_source_data_and_expiry_cannot_create_draft(self):
        for mutate in (
            lambda value: value.update(version=2),
            lambda value: value.update(note_body="private source text"),
            lambda value: value["selection"].update(note_body="nested private text"),
            lambda value: value.update(expires_at="2026-03-08T12:00:00Z"),
        ):
            value = fixture()
            mutate(value)
            original = json.loads(json.dumps(value))
            with self.subTest(value=value), patch("selection.plan") as planner:
                with self.assertRaises(ValueError):
                    create_meeting_draft(value, [MEETING_PLANNER_HANDLER], now=NOW)
                planner.assert_not_called()
                self.assertEqual(value, original)

    def test_terminal_portable_export_contains_only_the_date_envelope(self):
        value = fixture()
        value["expires_at"] = "2099-03-08T08:00:00-04:00"
        result = self.run_portable(value)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr, "")
        value["expires_at"] = "2099-03-08T12:00:00+00:00"
        self.assertEqual(json.loads(result.stdout), value)
        self.assertEqual(DateSelection.parse(json.loads(result.stdout)).selected_date.isoformat(),
                         "2026-03-08")

    def test_terminal_portable_refuses_expired_or_nonminimal_input(self):
        extra = fixture()
        extra["expires_at"] = "2099-03-08T12:00:00Z"
        extra["selection"]["note_body"] = "not part of the portable format"
        expired = fixture()
        expired["expires_at"] = "2000-01-01T00:00:00Z"
        for value in (expired, extra):
            with self.subTest(value=value):
                result = self.run_portable(value)
                self.assertEqual(result.returncode, 2)
                self.assertEqual(result.stdout, "")

    def run_portable(self, value):
        with TemporaryDirectory() as directory:
            path = Path(directory) / "date.json"
            original = json.dumps(value, indent=2)
            path.write_text(original, encoding="utf-8")
            result = subprocess.run(
                [sys.executable, str(Path(__file__).with_name("planner.py")),
                 "portable", "--selection-file", str(path)],
                capture_output=True, text=True, check=False, timeout=10,
            )
            self.assertEqual(path.read_text(encoding="utf-8"), original)
            return result

    def test_expiry_requires_timezone(self):
        value = fixture()
        value["expires_at"] = "2026-03-08T18:00:00"
        with self.assertRaisesRegex(ValueError, "time zone"):
            DateSelection.parse(value, now=NOW)


if __name__ == "__main__":
    unittest.main()
