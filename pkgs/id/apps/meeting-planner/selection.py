"""Versioned, minimal date selections and local Meeting Planner drafts."""

from dataclasses import dataclass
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
