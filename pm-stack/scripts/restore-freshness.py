#!/usr/bin/env python3
"""Report the per-store RPO freshness of the current pm-stack restore point.

Restore-planning reporter for #3989 criteria 4/5 (runbook
doc/pm-stack/COLD-RESTORE-RUNBOOK.md, steps 3-5 and 7). If the laptop
were lost at --now, the newest verified backup generation is the
restore point for every store inside it, and each store's data loss
is that generation's age measured against its own #1258 RPO target:
aggregator 15 min, Kaneo 1 h, Grist 24 h, Pad 24 h. The 2026-11-23
laptop-off drill record (doc/pm-stack/restore-drills/2026-11.md)
computed this table by hand from the generation timestamps; this
command prints it from the run record alone, so the number exists
before an incident, not only after a drill.

This is NOT a promotion gate. The gates (restore-point-check.py,
kaneo-cutover.sh promote, grist-pad-sync.sh --mode final) keep their
single flat age bound and their "consumers must not combine
generations" discipline; this reporter likewise reads exactly one
generation record, verifies it with the gate's own definition
(composed from restore-point-check.py, so the two can never drift),
and reports measured ages. A store past its target is a printed MISS
with the gap named, never a pass: the runbook rule is that targets
are claimed only when verified by a drill, and this reporter claims
no drill — only the restore point's age.

Argument contract (#3352): --record FILE [--now ISO8601], no
positionals or abbreviations; parsing completes before any file is
read. No writes, no network, no subprocesses.
Exit: 0 = generation verified and every store within its RPO target;
1 = generation unverified/unreadable, or any store past target (the
report still prints); 2 = usage error.
"""

import argparse
import json
import runpy
import sys
from datetime import datetime, timedelta, timezone
from pathlib import Path

# #1258 RPO targets as recorded in the runbook target table and in
# #3989 criterion 5. Order is the drill record's table order.
RPO_TARGETS = (
    ("aggregator", timedelta(minutes=15)),
    ("kaneo", timedelta(hours=1)),
    ("grist", timedelta(hours=24)),
    ("pad", timedelta(hours=24)),
)

# Verification reuses the gate's definition with an age bound that
# cannot trigger for any real record (100 years): the gate separates
# "verified" from "inside the flat 36 h bound", and this reporter
# needs the first without the second — freshness is judged per store
# below, against the #1258 targets, not by the gate's flat bound.
# Every other gate refusal (incomplete, no archive identity, a copy
# leg unverified, missing/invalid/future finish time) still applies.
VERIFY_ONLY_MAX_AGE_HOURS = 100 * 365 * 24


def _gate():
    directory = Path(__file__).resolve().parent
    return runpy.run_path(str(directory / "restore-point-check.py"))


def parse_now(value: str) -> datetime:
    try:
        parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError as exc:
        raise ValueError(f"--now is not an ISO 8601 timestamp: {value!r}") from exc
    if parsed.tzinfo is None:
        raise ValueError("--now must include a timezone")
    return parsed.astimezone(timezone.utc)


def parse_args(argv):
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--record", required=True)
    parser.add_argument("--now", default=None)
    args = parser.parse_args(argv)
    if args.now is not None:
        try:
            args.now = parse_now(args.now)
        except ValueError as exc:
            parser.error(str(exc))
    return args


def format_age(delta: timedelta) -> str:
    total = int(delta.total_seconds())
    if total >= 3600:
        return f"{total // 3600}h{(total % 3600) // 60:02d}m"
    if total >= 60:
        return f"{total // 60}m{total % 60:02d}s"
    return f"{total}s"


def evaluate(record, now: datetime):
    """Verify one generation record and judge its age per store.

    Returns (finished_iso, age, verdicts) where verdicts is a list of
    (store, target, within, gap) with gap = age - target (negative
    when within). Raises ValueError, with the gate's reason, when the
    generation is not a verified restore point.
    """
    finished_iso = _gate()["check_record_data"](
        record, VERIFY_ONLY_MAX_AGE_HOURS, now
    )
    finished = parse_now(finished_iso)
    age = now - finished
    verdicts = []
    for store, target in RPO_TARGETS:
        verdicts.append((store, target, age <= target, age - target))
    return finished_iso, age, verdicts


def evaluate_file(path: Path, now: datetime):
    try:
        record = json.loads(path.read_text())
    except (OSError, UnicodeError, json.JSONDecodeError) as exc:
        raise ValueError("record is unreadable or invalid JSON") from exc
    return evaluate(record, now)


def main(argv=None):
    args = parse_args(sys.argv[1:] if argv is None else argv)
    now = args.now if args.now is not None else datetime.now(timezone.utc)
    try:
        record = json.loads(Path(args.record).read_text())
    except (OSError, UnicodeError, json.JSONDecodeError):
        print(
            "restore-freshness: no verified restore point: record is unreadable or invalid JSON",
            file=sys.stderr,
        )
        return 1
    try:
        finished_iso, age, verdicts = evaluate(record, now)
    except ValueError as exc:
        print(
            f"restore-freshness: no verified restore point: {exc}",
            file=sys.stderr,
        )
        return 1
    date = record.get("date")
    digest = record.get("archiveSha256")
    print(
        f"RESTORE POINT: generation {date} finished {finished_iso}; "
        f"archive sha256 {digest[:12]}…; local/R2/Drive verified"
    )
    print(f"AGE AT {now.isoformat().replace('+00:00', 'Z')}: {format_age(age)}")
    misses = 0
    for store, target, within, gap in verdicts:
        if within:
            print(
                f"{store} RPO: age {format_age(age)} vs target "
                f"{format_age(target)} — WITHIN (margin {format_age(-gap)})"
            )
        else:
            misses += 1
            print(
                f"{store} RPO: age {format_age(age)} vs target "
                f"{format_age(target)} — EXCEEDS by {format_age(gap)}"
            )
    if misses:
        print(
            f"VERDICT: NOT FRESH — {misses} of {len(verdicts)} stores past RPO target"
        )
        return 1
    print(f"VERDICT: FRESH — all {len(verdicts)} stores within RPO targets")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
