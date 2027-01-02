"""Minimal worker: classify a payload's datetime parts and type.

Stdlib only. ``classify`` is pure; ``Worker.handle`` adds auto-queueing of
batchable work into the (held) Colab batch queue.
"""

from __future__ import annotations

import re
from dataclasses import asdict, dataclass
from datetime import date, datetime, time
from typing import Any

DOW_NAMES = (
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
)
_DOW_RE = re.compile(
    r"\b(" + "|".join(DOW_NAMES) + r"|mon|tue|tues|wed|thu|thur|thurs|fri|sat|sun)\b",
    re.I,
)
_DOW_ALIAS = {
    "mon": 0,
    "tue": 1,
    "tues": 1,
    "wed": 2,
    "thu": 3,
    "thur": 3,
    "thurs": 3,
    "fri": 4,
    "sat": 5,
    "sun": 6,
}
_DATE_RE = re.compile(r"\b(\d{4})-(\d{1,2})-(\d{1,2})\b")
_TIME_RE = re.compile(r"\b(\d{1,2}):(\d{2})(?::(\d{2}))?\s*([AaPp][Mm])?\b")
_URL_RE = re.compile(r"^https?://\S+$")
_ID_RE = re.compile(r"^[A-Za-z][\w.-]*[:/][\w./-]+$|^[0-9a-f]{8}-[0-9a-f-]{27,}$", re.I)


@dataclass(frozen=True)
class Classification:
    type: str  # datetime|date|time|weekday|url|id|number|text|empty
    year: int | None = None
    month: int | None = None
    day: int | None = None
    hour: int | None = None
    minute: int | None = None
    dow: int | None = None  # Monday=0 .. Sunday=6

    @property
    def dow_name(self) -> str | None:
        return DOW_NAMES[self.dow] if self.dow is not None else None

    def to_dict(self) -> dict[str, Any]:
        return {**asdict(self), "dow_name": self.dow_name}


def _from_datetime(dt: datetime) -> Classification:
    return Classification(
        "datetime", dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.weekday()
    )


def classify(value: Any) -> Classification:
    """Classify ``value``: extract Y/M/D/H/min/DOW when present, plus a type.

    Accepts datetime/date/time objects, ISO strings, free text containing a
    date/time/weekday, urls, ids, numbers, and plain text. Invalid calendar
    dates (e.g. 2027-02-30) fall through to ``text`` rather than raising.
    """
    if value is None or (isinstance(value, str) and not value.strip()):
        return Classification("empty")
    if isinstance(value, datetime):
        return _from_datetime(value)
    if isinstance(value, date):
        return Classification(
            "date", value.year, value.month, value.day, dow=value.weekday()
        )
    if isinstance(value, time):
        return Classification("time", hour=value.hour, minute=value.minute)
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        return Classification("number")
    if isinstance(value, dict):
        # Prefer an explicit timestamp-ish field, else classify the type tag.
        for key in ("timestamp", "datetime", "date", "time", "at", "when"):
            if key in value:
                inner = classify(value[key])
                if inner.type != "empty":
                    return inner
        return Classification(str(value.get("type") or "text"))

    text = str(value).strip()
    # ISO datetime first (date-only strings fall through to "date" below).
    if ":" in text:
        try:
            return _from_datetime(datetime.fromisoformat(text.replace("Z", "+00:00")))
        except ValueError:
            pass

    year = month = day = hour = minute = dow = None
    kind = None
    m = _DATE_RE.search(text)
    if m:
        y, mo, d = (int(g) for g in m.groups())
        try:
            dow = date(y, mo, d).weekday()
            year, month, day, kind = y, mo, d, "date"
        except ValueError:
            pass
    t = _TIME_RE.search(text)
    if t:
        h, mi = int(t.group(1)), int(t.group(2))
        ampm = (t.group(4) or "").lower()
        if ampm == "pm" and h < 12:
            h += 12
        elif ampm == "am" and h == 12:
            h = 0
        if 0 <= h <= 23 and 0 <= mi <= 59:
            hour, minute = h, mi
            kind = "datetime" if kind == "date" else "time"
    if dow is None:
        w = _DOW_RE.search(text)
        if w:
            name = w.group(1).lower()
            dow = _DOW_ALIAS.get(
                name, DOW_NAMES.index(name) if name in DOW_NAMES else None
            )
            kind = kind or "weekday"
    if kind:
        return Classification(kind, year, month, day, hour, minute, dow)
    if _URL_RE.match(text):
        return Classification("url")
    if _ID_RE.match(text):
        return Classification("id")
    try:
        float(text)
        return Classification("number")
    except ValueError:
        return Classification("text")


#: Types worth sending to a Colab batch rather than handling inline.
BATCHABLE_TYPES = frozenset({"text", "url", "id"})


class Worker:
    """Minimal worker: classify, then auto-queue batchable jobs (held)."""

    def __init__(self, queue: Any = None, artifact_store: Any = None):
        self.queue = queue
        self.artifact_store = artifact_store

    def handle(self, job: Any) -> dict[str, Any]:
        payload = job.get("payload", job) if isinstance(job, dict) else job
        cls = classify(payload)
        result: dict[str, Any] = {"classification": cls.to_dict(), "queued": False}
        if self.artifact_store is not None:
            # Artifact first, queue second: the store never depends on the queue.
            result["artifact_id"] = self.artifact_store.put(
                payload
                if isinstance(payload, (str, bytes, dict, list))
                else str(payload)
            )
        if self.queue is not None and cls.type in BATCHABLE_TYPES:
            batch = self.queue.auto_enqueue(
                {
                    "payload": payload,
                    "classification": cls.to_dict(),
                    "artifact_id": result.get("artifact_id"),
                }
            )
            result.update(queued=True, batch_id=batch.id, batch_state=batch.state)
        return result
