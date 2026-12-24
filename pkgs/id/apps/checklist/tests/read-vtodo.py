"""Read checklist export bytes with both icalendar and vobject.

Usage: python read-vtodo.py FIRST.ics SECOND.ics
The acceptance scenario uses one open item containing folded Unicode text
and one completed item. Both files must be byte-identical host outputs.
"""
import argparse
from pathlib import Path

import vobject
from icalendar import Calendar


def read_icalendar(data):
    tasks = Calendar.from_ical(data).walk("VTODO")
    return sorted((str(t["UID"]), str(t["SUMMARY"]), str(t["STATUS"])) for t in tasks)


def read_vobject(data):
    calendar = vobject.readOne(data.decode("utf-8"))
    return sorted((t.uid.value, t.summary.value, t.status.value) for t in calendar.vtodo_list)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("first", type=Path)
    parser.add_argument("second", type=Path)
    args = parser.parse_args()
    data = args.first.read_bytes()
    if data != args.second.read_bytes():
        raise ValueError("Web and terminal calendar bytes differ")
    lines = data.split(b"\r\n")
    if lines[0] != b"BEGIN:VCALENDAR" or lines[-2:] != [b"END:VCALENDAR", b""]:
        raise ValueError("Missing calendar framing or final CRLF")
    if any(len(line) > 75 or b"\n" in line or b"\r" in line for line in lines):
        raise ValueError("Invalid physical line length or line ending")
    if not any(line.startswith(b" ") for line in lines):
        raise ValueError("The acceptance fixture must exercise UTF-8 folding")
    if any(marker in data for marker in (b"alice", b"bob", b"Unrelated private", b"Obsolete task")):
        raise ValueError("An unrelated task or replica leaked into the snapshot")
    decoded = read_icalendar(data)
    if decoded != read_vobject(data):
        raise ValueError("Independent readers disagree on UID, summary or completion")
    expected = sorted([("Call Zoë; " + "café, " * 12 + "tomorrow", "NEEDS-ACTION"),
                       ("Buy milk", "COMPLETED")])
    if sorted((title, status) for _, title, status in decoded) != expected:
        raise ValueError(f"Unexpected user-visible tasks: {decoded!r}")
    if len({uid for uid, _, _ in decoded if uid}) != 2:
        raise ValueError("Expected two distinct persistent UIDs")
    print("Two hosts emitted identical bytes; icalendar and vobject agreed on both tasks.")


if __name__ == "__main__":
    main()
