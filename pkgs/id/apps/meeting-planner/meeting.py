"""Timezone resolution, shared working windows and RFC 5545 export."""

from dataclasses import dataclass
from datetime import UTC, datetime, time, timedelta
import re
from uuid import NAMESPACE_URL, uuid5
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError


def zone(name):
    try:
        return ZoneInfo(name)
    except (ValueError, ZoneInfoNotFoundError) as exc:
        raise ValueError(f"Unknown IANA time zone: {name}") from exc


def resolve(value, origin, occurrence):
    if not re.fullmatch(r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}", value):
        raise ValueError("Enter a local date and time in YYYY-MM-DDTHH:MM format.")
    wall = datetime.fromisoformat(value)
    if not 1900 <= wall.year <= 2099:
        raise ValueError("Choose a year from 1900 through 2099.")
    if occurrence not in ("ask", "earlier", "later"):
        raise ValueError("Choose ask, earlier or later for a repeated local time.")
    instants = set()
    for fold in (0, 1):
        candidate = wall.replace(tzinfo=origin, fold=fold).astimezone(UTC)
        if candidate.astimezone(origin).replace(tzinfo=None) == wall:
            instants.add(candidate)
    if not instants:
        raise ValueError("That local time does not exist. Choose a time outside the clock change.")
    if len(instants) > 1 and occurrence == "ask":
        raise ValueError("That local time occurs twice. Choose the earlier or later occurrence.")
    return max(instants) if occurrence == "later" else min(instants)


@dataclass(frozen=True)
class Meeting:
    start: datetime
    duration: timedelta
    zones: tuple[ZoneInfo, ...]
    title: str

    def times(self, start):
        return [(z.key, start.astimezone(z), (start + self.duration).astimezone(z)) for z in self.zones]

    def suggestions(self):
        for step in range(49):
            start = self.start + timedelta(minutes=step * 30)
            if all(a.date() == b.date() and a.weekday() < 5 and a.time() >= time(9)
                   and b.time() <= time(17) for _, a, b in self.times(start)):
                yield start


def plan(at, origin, destinations, minutes, occurrence, title):
    names = [origin, *(part.strip() for part in destinations.split(",") if part.strip())]
    if len(names) > 9:
        raise ValueError("Enter up to eight destination time zones.")
    zones = tuple(zone(name) for name in dict.fromkeys(names))
    if not re.fullmatch(r"[0-9]{1,3}", str(minutes)) or not 1 <= int(minutes) <= 240:
        raise ValueError("Duration must be 1 to 240 minutes.")
    title = title.strip()
    if not title or len(title) > 120 or not title.isprintable():
        raise ValueError("Enter a meeting title of 1 to 120 printable characters.")
    return Meeting(resolve(at, zones[0], occurrence), timedelta(minutes=int(minutes)), zones, title)


def local_text(value):
    return value.isoformat(sep=" ", timespec="minutes")


def ical_lines(value):
    """Fold at 75 octets, preserving UTF-8 code points and counting the continuation space."""
    line = bytearray()
    for char in value:
        encoded = char.encode("utf-8")
        if len(line) + len(encoded) > 75:
            yield bytes(line)
            line = bytearray(b" ")
        line.extend(encoded)
    yield bytes(line)


def calendar(meeting, start):
    utc = "%Y%m%dT%H%M%SZ"
    begin = start.strftime(utc)
    end = (start + meeting.duration).strftime(utc)
    uid = uuid5(NAMESPACE_URL, f"id:meeting-planner/{begin}/{end}/{meeting.title}")
    summary = meeting.title.replace("\\", "\\\\").replace(",", "\\,").replace(";", "\\;")
    fields = ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//developing.today//ID Meeting Planner//EN",
              "BEGIN:VEVENT", f"UID:{uid}@meeting-planner.id", f"DTSTAMP:{datetime.now(UTC):{utc}}",
              f"DTSTART:{begin}", f"DTEND:{end}", f"SUMMARY:{summary}", "END:VEVENT", "END:VCALENDAR"]
    return b"\r\n".join(line for field in fields for line in ical_lines(field)) + b"\r\n"
