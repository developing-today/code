#!/usr/bin/env python3
"""babysitter-escalation.py - validate + tally babysitter-escalation:v1 records (#5065).

Operator script argument contract (#3352): the whole command line is
    babysitter-escalation.py [--format text|json] <file> [<file> ...]
Files are read as text; `-` reads stdin. Anything else is a usage
error (exit 2) before any file is read. The tool is read-only.

Oracle: the #2021 babysitter design, section 4 (goal file
files/opencode-babysitter-design-2026-11-03.md), as implemented in the
conductor instruction's "Escalation records (babysitter-escalation:v1)"
section (#5065 / task 16803). A record is a JSON object with
schema == "babysitter-escalation:v1" and every section-4 field present
(null only where the shape allows: bound.task_id / bound.issue /
bound.pr / blocker_verbatim). Records are extracted from fenced JSON
blocks, bare JSON objects, and agent-note comment bodies alike: the
three delivery channels (cycle report, bound-issue note, step-4 park
reason) all carry the same record, so one tally reads any of them.

Validation, per record:
- all top-level fields present: schema, session_id, location, bound,
  verdict, first_seen_at, last_activity_at, stall_minutes, pool,
  nudges_used_today, ladder_step_reached, action_taken,
  blocker_verbatim, recommended_next, evidence;
- bound carries task_id / issue / pr; pool carries provider / model /
  used_percent / state;
- verdict is one of the seven design values; pool.state is one of
  open / walled / unknown;
- ladder_step_reached is an int in 1..4; stall_minutes and
  nudges_used_today are non-negative ints; evidence is a list;
- first_seen_at / last_activity_at parse as ISO-8601, and
  stall_minutes equals the whole-minute difference between them
  (the instruction's field rule) when both parse.

Exit status: 0 when every record found is valid (zero records is a
valid, countable outcome - a cycle that escalated nothing), 1 when
any record is invalid, 2 on usage / unreadable input.
"""

import json
import re
import sys
from datetime import datetime

SCHEMA = "babysitter-escalation:v1"
VERDICTS = (
    "stalled",
    "waiting",
    "errored",
    "walled",
    "blocked",
    "done-unreported",
    "finished-unverified",
)
POOL_STATES = ("open", "walled", "unknown")
TOP_FIELDS = (
    "schema",
    "session_id",
    "location",
    "bound",
    "verdict",
    "first_seen_at",
    "last_activity_at",
    "stall_minutes",
    "pool",
    "nudges_used_today",
    "ladder_step_reached",
    "action_taken",
    "blocker_verbatim",
    "recommended_next",
    "evidence",
)
BOUND_FIELDS = ("task_id", "issue", "pr")
POOL_FIELDS = ("provider", "model", "used_percent", "state")
NULLABLE_TOP = ("blocker_verbatim",)
NULLABLE_BOUND = ("task_id", "issue", "pr")

USAGE = "usage: babysitter-escalation.py [--format text|json] <file> [<file> ...]"


def parse_args(argv):
    fmt = "text"
    files = []
    i = 0
    while i < len(argv):
        arg = argv[i]
        if arg == "--format":
            i += 1
            if i >= len(argv) or argv[i] not in ("text", "json"):
                raise ValueError(USAGE)
            fmt = argv[i]
        elif arg.startswith("-") and arg != "-":
            raise ValueError(USAGE)
        else:
            files.append(arg)
        i += 1
    if not files:
        raise ValueError(USAGE)
    return fmt, files


def _candidate_objects(text):
    """Yield parsed JSON objects that claim the escalation schema.

    Scans fenced blocks and any balanced {...} span containing the
    schema string; unparseable spans claiming the schema are yielded
    as ("__unparseable__", span) so they count as invalid records,
    never silently dropped.
    """
    spans = []
    for m in re.finditer(r"```(?:json)?\s*\n(.*?)```", text, re.DOTALL):
        spans.append(m.group(1))
    # Balanced-brace scan over the whole text (fenced blocks included;
    # dedup by span text below).
    depth = 0
    start = None
    in_str = False
    esc = False
    for idx, ch in enumerate(text):
        if in_str:
            if esc:
                esc = False
            elif ch == "\\":
                esc = True
            elif ch == '"':
                in_str = False
            continue
        if ch == '"':
            in_str = True
        elif ch == "{":
            if depth == 0:
                start = idx
            depth += 1
        elif ch == "}":
            if depth:
                depth -= 1
                if depth == 0 and start is not None:
                    spans.append(text[start : idx + 1])
                    start = None
    seen = set()
    for span in spans:
        if SCHEMA not in span:
            continue
        try:
            obj = json.loads(span)
        except Exception:
            if span not in seen:
                seen.add(span)
                yield ("__unparseable__", span)
            continue
        if isinstance(obj, dict) and obj.get("schema") == SCHEMA:
            canonical = json.dumps(obj, sort_keys=True)
            if canonical not in seen:
                seen.add(canonical)
                yield obj


def _parse_ts(value):
    if not isinstance(value, str):
        return None
    try:
        return datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError:
        return None


def _is_nonneg_int(value):
    return isinstance(value, int) and not isinstance(value, bool) and value >= 0


def validate_record(record):
    """Return the list of validation errors for one record ([] = valid)."""
    if isinstance(record, tuple) and record and record[0] == "__unparseable__":
        return ["record claims the schema but is not parseable JSON"]
    errors = []
    for field in TOP_FIELDS:
        if field not in record:
            errors.append(f"missing field: {field}")
        elif record[field] is None and field not in NULLABLE_TOP:
            errors.append(f"field must not be null: {field}")
    if errors:
        return errors
    bound = record["bound"]
    if not isinstance(bound, dict):
        errors.append("bound must be an object")
    else:
        for field in BOUND_FIELDS:
            if field not in bound:
                errors.append(f"missing field: bound.{field}")
    pool = record["pool"]
    if not isinstance(pool, dict):
        errors.append("pool must be an object")
    else:
        for field in POOL_FIELDS:
            if field not in pool:
                errors.append(f"missing field: pool.{field}")
            elif pool[field] is None:
                errors.append(f"field must not be null: pool.{field}")
    if record["verdict"] not in VERDICTS:
        errors.append(f"verdict not in design vocabulary: {record['verdict']!r}")
    if isinstance(pool, dict) and pool.get("state") not in POOL_STATES:
        errors.append(f"pool.state not in design vocabulary: {pool.get('state')!r}")
    if not _is_nonneg_int(record["stall_minutes"]):
        errors.append("stall_minutes must be a non-negative int")
    if not _is_nonneg_int(record["nudges_used_today"]):
        errors.append("nudges_used_today must be a non-negative int")
    step = record["ladder_step_reached"]
    if not (isinstance(step, int) and not isinstance(step, bool) and 1 <= step <= 4):
        errors.append("ladder_step_reached must be an int in 1..4")
    if not isinstance(record["evidence"], list):
        errors.append("evidence must be a list")
    first = _parse_ts(record["first_seen_at"])
    last = _parse_ts(record["last_activity_at"])
    if first is None:
        errors.append("first_seen_at is not ISO-8601")
    if last is None:
        errors.append("last_activity_at is not ISO-8601")
    if (
        first is not None
        and last is not None
        and _is_nonneg_int(record["stall_minutes"])
    ):
        expected = int((last - first).total_seconds() // 60)
        if record["stall_minutes"] != expected:
            errors.append(
                f"stall_minutes {record['stall_minutes']} != whole minutes "
                f"between first_seen_at and last_activity_at ({expected})"
            )
    return errors


def tally(texts):
    """(records, report) for an iterable of source texts."""
    records = []
    for text in texts:
        records.extend(_candidate_objects(text))
    report = {
        "schema": SCHEMA,
        "records": len(records),
        "valid": 0,
        "invalid": 0,
        "by_verdict": {},
        "by_ladder_step": {},
        "errors": [],
    }
    for idx, record in enumerate(records):
        errors = validate_record(record)
        if errors:
            report["invalid"] += 1
            for err in errors:
                report["errors"].append({"record": idx, "error": err})
            continue
        report["valid"] += 1
        report["by_verdict"][record["verdict"]] = (
            report["by_verdict"].get(record["verdict"], 0) + 1
        )
        step = str(record["ladder_step_reached"])
        report["by_ladder_step"][step] = report["by_ladder_step"].get(step, 0) + 1
    return records, report


def main(argv):
    try:
        fmt, files = parse_args(argv)
    except ValueError as exc:
        print(str(exc), file=sys.stderr)
        return 2
    texts = []
    for path in files:
        try:
            texts.append(sys.stdin.read() if path == "-" else open(path).read())
        except OSError as exc:
            print(f"unreadable input {path}: {exc}", file=sys.stderr)
            return 2
    _, report = tally(texts)
    if fmt == "json":
        print(json.dumps(report, indent=2, sort_keys=True))
    else:
        print(
            f"{SCHEMA}: {report['records']} record(s), "
            f"{report['valid']} valid, {report['invalid']} invalid"
        )
        for verdict, count in sorted(report["by_verdict"].items()):
            print(f"  verdict {verdict}: {count}")
        for step, count in sorted(report["by_ladder_step"].items()):
            print(f"  ladder step {step}: {count}")
        for entry in report["errors"]:
            print(f"  record {entry['record']}: {entry['error']}")
    return 1 if report["invalid"] else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
