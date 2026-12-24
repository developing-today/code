"""Versioned, minimal date selections and local Meeting Planner drafts."""

from contextlib import closing
from dataclasses import dataclass
import json
import os
from pathlib import Path
import secrets
import sqlite3
from datetime import UTC, date, datetime
from typing import Mapping, Sequence

from meeting import Meeting, plan


SELECTION_VERSION = 1
CONTENT_TYPE = "application/vnd.id.calendar-date+json"
ACTION = "meeting.create-draft"


@dataclass(frozen=True)
class DateSelection:
    """A date-only selection; deliberately carries no source note or account data."""

    selected_date: date
    expires_at: datetime

    @classmethod
    def parse(cls, value: Mapping[str, object], *, now: datetime | None = None) -> "DateSelection":
        if not isinstance(value, Mapping):
            raise ValueError("Selection must be an object.")
        if set(value) != {"version", "content_type", "action", "selection", "expires_at"}:
            raise ValueError("Selection must contain only the versioned date-transfer fields.")
        if type(value["version"]) is not int or value["version"] != SELECTION_VERSION:
            raise ValueError("Unsupported selection version.")
        if value["content_type"] != CONTENT_TYPE or value["action"] != ACTION:
            raise ValueError("Unsupported selection type or action.")
        selected = value["selection"]
        if not isinstance(selected, Mapping) or set(selected) != {"date"}:
            raise ValueError("Selection payload must contain only one calendar date.")
        raw_date = selected["date"]
        if not isinstance(raw_date, str):
            raise ValueError("Selected date must be YYYY-MM-DD.")
        try:
            chosen_date = date.fromisoformat(raw_date)
        except ValueError as exc:
            raise ValueError("Selected date must be YYYY-MM-DD.") from exc
        if chosen_date.isoformat() != raw_date:
            raise ValueError("Selected date must be YYYY-MM-DD.")
        raw_expiry = value["expires_at"]
        if not isinstance(raw_expiry, str):
            raise ValueError("Selection expiry must be an ISO timestamp with a time zone.")
        try:
            expiry = datetime.fromisoformat(raw_expiry.replace("Z", "+00:00"))
        except ValueError as exc:
            raise ValueError("Selection expiry must be an ISO timestamp with a time zone.") from exc
        if expiry.tzinfo is None or expiry.utcoffset() is None:
            raise ValueError("Selection expiry must be an ISO timestamp with a time zone.")
        current = now or datetime.now(UTC)
        if current.tzinfo is None or current.utcoffset() is None:
            raise ValueError("Current time must include a time zone.")
        if current >= expiry:
            raise ValueError("Selection has expired.")
        try:
            expiry.astimezone(UTC)
        except OverflowError as exc:
            raise ValueError("Selection expiry falls outside the calendar.") from exc
        return cls(chosen_date, expiry)


@dataclass(frozen=True)
class Handler:
    id: str
    content_types: tuple[str, ...]
    actions: tuple[str, ...]
    fixed_origin: str | None = None

    def __post_init__(self) -> None:
        if not self.id or not self.id.isprintable():
            raise ValueError("Handler id must be non-empty printable text.")

    def accepts(self) -> bool:
        return CONTENT_TYPE in self.content_types and ACTION in self.actions


MEETING_PLANNER_HANDLER = Handler("meeting-planner", (CONTENT_TYPE,), (ACTION,))
UTC_PLANNER_HANDLER = Handler("meeting-planner-utc", (CONTENT_TYPE,), (ACTION,), "UTC")
LOCAL_DATE_DESTINATIONS = {
    "none": (),
    "local": (MEETING_PLANNER_HANDLER,),
    "utc": (UTC_PLANNER_HANDLER,),
    "both": (MEETING_PLANNER_HANDLER, UTC_PLANNER_HANDLER),
}


@dataclass(frozen=True)
class Resolution:
    status: str
    candidates: tuple[Handler, ...]
    recipient: Handler | None = None


@dataclass(frozen=True)
class MeetingDraft:
    selected_date: date
    recipient: str
    meeting: Meeting
    status: str = "draft"

    def cancel(self) -> "MeetingDraft":
        """Cancel only this local draft; the immutable source selection is untouched."""
        return MeetingDraft(self.selected_date, self.recipient, self.meeting, "cancelled")


def resolve_handler(selection: DateSelection, handlers: Sequence[Handler],
                    recipient: str | None = None) -> Resolution:
    # The selection parameter is intentional: callers must validate expiry before lookup.
    if not isinstance(selection, DateSelection):
        raise ValueError("A validated, unexpired selection is required.")
    candidates = tuple(handler for handler in handlers if handler.accepts())
    if len({handler.id for handler in candidates}) != len(candidates):
        raise ValueError("Installed handler ids must be unique.")
    if not candidates:
        if recipient is not None:
            raise ValueError("No installed handler accepts this selection; use the portable fallback.")
        return Resolution("portable", candidates)
    if recipient is None:
        if len(candidates) == 1:
            return Resolution("ready", candidates, candidates[0])
        return Resolution("choose-recipient", candidates)
    for handler in candidates:
        if handler.id == recipient:
            return Resolution("ready", candidates, handler)
    raise ValueError("Choose one of the listed handlers that accepts this selection.")


def create_meeting_draft(value: Mapping[str, object], handlers: Sequence[Handler], *,
                         recipient: str | None = None, origin: str = "UTC",
                         now: datetime | None = None) -> tuple[Resolution, MeetingDraft | None]:
    """Resolve a date selection into a local draft without mutating its source."""
    selection = DateSelection.parse(value, now=now)
    resolution = resolve_handler(selection, handlers, recipient)
    if resolution.status != "ready" or resolution.recipient is None:
        return resolution, None
    # Keep the selected wall-calendar day in the selected zone across DST changes.
    zone = resolution.recipient.fixed_origin or origin
    meeting = plan(f"{selection.selected_date.isoformat()}T09:00", zone, "", "30", "ask", "Team meeting")
    return resolution, MeetingDraft(selection.selected_date, resolution.recipient.id, meeting)


class Handoffs:
    """Opt-in local journal. Each ticket can select at most one draft, across restarts."""

    def __init__(self, path):
        self.path = Path(path).absolute()

    def issue(self, value):
        DateSelection.parse(value)
        ticket = secrets.token_hex(16)
        # Only an explicit offer creates a journal. Normal reviews never start one.
        try:
            os.close(os.open(self.path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600))
        except FileExistsError:
            pass
        with closing(self.connect()) as db, db:
            db.execute("""CREATE TABLE IF NOT EXISTS date_drafts (
                ticket TEXT PRIMARY KEY, selection TEXT NOT NULL, recipient TEXT, origin TEXT
            )""")
            db.execute("INSERT INTO date_drafts(ticket, selection) VALUES (?, ?)",
                       (ticket, json.dumps(value)))
        return ticket

    def connect(self):
        return sqlite3.connect(self.path.as_uri() + "?mode=rw", uri=True)

    @staticmethod
    def read(db, ticket):
        row = db.execute("SELECT selection, recipient, origin FROM date_drafts WHERE ticket = ?",
                         (ticket,)).fetchone()
        if row is None:
            raise ValueError("Unknown or revoked handoff.")
        value = json.loads(row[0])
        DateSelection.parse(value)
        return value, row[1], row[2]

    def open(self, ticket, recipient, origin):
        with closing(self.connect()) as db:
            value, saved_recipient, saved_origin = self.read(db, ticket)
        if saved_recipient is not None:
            if saved_recipient == UTC_PLANNER_HANDLER.id:
                origin = "UTC"
            if recipient not in (None, saved_recipient) or origin not in (None, saved_origin):
                raise ValueError("This handoff already saved a different draft.")
            return value, saved_recipient, saved_origin, True
        return value, recipient, origin or "UTC", False

    def prune_expired(self, *, apply=False):
        """Count or delete at most 100 expired journal rows, never source files."""
        with closing(self.connect()) as db, db:
            db.execute("BEGIN IMMEDIATE" if apply else "BEGIN")
            cutoff = datetime.now(UTC)
            earliest = datetime.min.replace(tzinfo=UTC)
            expired = []
            for ticket, encoded in db.execute("SELECT ticket, selection FROM date_drafts ORDER BY ticket"):
                selection = DateSelection.parse(json.loads(encoded), now=earliest)
                if selection.expires_at <= cutoff:
                    expired.append((ticket,))
                    if len(expired) == 100:
                        break
            if apply:
                db.executemany("DELETE FROM date_drafts WHERE ticket = ?", expired)
            return len(expired)

    def revoke(self, ticket):
        with closing(self.connect()) as db, db:
            # A repeat is safe. Revocation cannot roll back an accepted draft.
            db.execute("DELETE FROM date_drafts WHERE ticket = ? AND recipient IS NULL", (ticket,))
            if db.execute("SELECT 1 FROM date_drafts WHERE ticket = ?", (ticket,)).fetchone():
                raise ValueError("This draft has already been saved.")

    def save(self, ticket, handlers, recipient, origin):
        # Serialize with revoke and competing recipients. Validate after taking the lock.
        with closing(self.connect()) as db, db:
            db.execute("BEGIN IMMEDIATE")
            value, saved_recipient, saved_origin = self.read(db, ticket)
            if recipient == UTC_PLANNER_HANDLER.id:
                origin = "UTC"
            if saved_recipient is not None and (recipient, origin) != (saved_recipient, saved_origin):
                raise ValueError("This handoff already saved a different draft.")
            resolution, draft = create_meeting_draft(value, handlers, recipient=recipient, origin=origin)
            if draft is None or recipient is None:
                raise ValueError("Choose an installed destination before saving.")
            if saved_recipient is None:
                db.execute("UPDATE date_drafts SET recipient = ?, origin = ? WHERE ticket = ?",
                           (draft.recipient, origin, ticket))
        return value, resolution, draft
