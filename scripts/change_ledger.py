#!/usr/bin/env python3
"""Check the pool change-event ledger against config changes (#1334 / #1339).

The steward spec (#1339, child of epic #1334) says the change-event
ledger is append-only and every decision is an event — timestamp, pool,
the change (PR link or proposal), rationale, expected effect, the
pool's window, and a quota snapshot before — and that "a config change
with no ledger event ... is a defect". This script is the check the
meta-reviewer (#1340) runs: given a ledger file and a list of config
changes in a window, it reports which changes have no matching event
and which events are malformed or incomplete.

Ledger formats:

- JSONL, one event per line, fields per #1339:
  timestamp (ISO-8601), pool, change (PR link, "PR #N", or "commit <sha>"),
  rationale, expected_effect, window, before_snapshot (non-empty object).
  outcome (measured follow-up) is optional and appended later.
- The steward's append-only Markdown ledger, headed by
  `## <UTC ISO> — <change|no-change> — <summary>`, with `Pools before`,
  `Change`, `Rationale`, `Expected effect`, and `Review-by` bullets.
  `Change` references to a PR or commit are matched against config history.

Changes file: JSON produced from the canonical config's history:
  {"config": ".opencode/opencode.jsonc",
   "window": {"since": "2026-10-27", "until": "2026-11-23"},
   "changes": [{"pr": 13838, "sha": "...", "date": "...", "title": "..."}]}
  One entry per merged PR touching the config in the window (commits
  grouped by PR via GET /repos/{owner}/{repo}/commits/{sha}/pulls);
  a direct-to-main commit is its own entry with "pr": null and its sha.
  Generate the commit list with:
    gh api "repos/developing-today/code/commits?path=.opencode/opencode.jsonc\
      &since=2026-10-27T00:00:00Z&per_page=100" --paginate \
      --jq '.[] | [.sha, .commit.author.date, (.commit.message | split("\\n")[0])] | @tsv'

Argument contract (#3352): the whole command line is declared here
(one subcommand, required input options plus explicitly listed optional flags);
anything unaccounted for is a usage error naming the offending argument, exit 2.
Exit codes: 0 every change matched and no defective event; 1 unmatched or
malformed change/event, or (with --require-impact) a matched change missing
its measured follow-up after 24 hours; 2 usage error or unreadable inputs.

Usage:
  python3 -I scripts/change_ledger.py check \
    --ledger ~/workspace/goals/keep-the-four-repos-healthy/hidden_files/pool-change-ledger.md \
    --changes /tmp/config-changes.json [--require-impact] [--as-of ISO-8601]
  python3 -I scripts/change_ledger.py correlate \
    --ledger ~/workspace/goals/keep-the-four-repos-healthy/hidden_files/pool-change-ledger.md \
    --changes /tmp/config-changes.json
"""

import argparse
import json
import re
import sys
from datetime import datetime, timedelta, timezone

REQUIRED_TEXT_FIELDS = (
    "timestamp",
    "pool",
    "change",
    "rationale",
    "expected_effect",
    "window",
)
PR_RE = re.compile(r"(?:pull/|#)(\d+)")
SHA_RE = re.compile(r"\b[0-9a-f]{40}\b")
MARKDOWN_HEADING_RE = re.compile(
    r"^## (?P<timestamp>\d{4}-\d{2}-\d{2}T\d{2}:\d{2}(?::\d{2})?Z)"
    r" — (?P<kind>change|no-change) — (?P<summary>.*)$"
)
MARKDOWN_FIELD_RE = re.compile(
    r"^- (?:(?P<field>Pools before|Snapshot|Hub snapshot|Quota picture)"
    r"(?: \([^\n]*\))?|"
    r"(?P<other>Change|Rationale|Balance judgment|Expected effect|"
    r"Review-by|Outcome|Impact|Measured impact)"
    r"(?: \([^\n]*\))?):\s*(?P<value>.*)$"
)


class Parser(argparse.ArgumentParser):
    """argparse that names unaccounted-for arguments per #3352."""

    def error(self, message):
        message = message.replace("unrecognized arguments", "unexpected argument")
        super().error(message)


def build_parser():
    parser = Parser(
        prog="change_ledger.py",
        description="Check the pool change-event ledger "
        "against config changes (#1339).",
    )
    sub = parser.add_subparsers(dest="command", required=True)
    check = sub.add_parser("check", help="check a ledger against a changes file")
    check.add_argument(
        "--ledger", required=True, help="path to a JSONL or steward Markdown ledger"
    )
    check.add_argument("--changes", required=True, help="path to the changes JSON file")
    check.add_argument(
        "--require-impact",
        action="store_true",
        help="fail when a matched change is over 24h old without a measured outcome",
    )
    check.add_argument(
        "--as-of",
        help="ISO-8601 audit time (defaults to current UTC time; useful for replay)",
    )
    correlate = sub.add_parser(
        "correlate",
        help="find config changes bracketed by unique ledger observations",
    )
    correlate.add_argument(
        "--ledger", required=True, help="path to a Markdown or JSONL ledger"
    )
    correlate.add_argument(
        "--changes", required=True, help="path to the changes JSON file"
    )
    return parser


def _valid_timestamp(value):
    if not isinstance(value, str) or not value:
        return False
    try:
        datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError:
        return False
    return True


def _parse_timestamp(value):
    """Parse ISO-8601 values, treating a date-only value as UTC midnight."""
    if not _valid_timestamp(value):
        return None
    parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
    return parsed if parsed.tzinfo is not None else parsed.replace(tzinfo=timezone.utc)


IMPACT_REVIEW_HOURS = 24
UNMEASURED_OUTCOME_PLACEHOLDERS = {
    "n/a",
    "na",
    "none",
    "not measured",
    "not yet measured",
    "pending",
    "tbd",
    "unknown",
}


def _as_of_timestamp(value):
    if value is None:
        return datetime.now(timezone.utc)
    if isinstance(value, datetime):
        return value if value.tzinfo is not None else value.replace(tzinfo=timezone.utc)
    parsed = _parse_timestamp(value)
    if parsed is None:
        raise ValueError("as_of must be an ISO-8601 timestamp")
    return parsed


def _has_outcome(value):
    if isinstance(value, str):
        normalized = value.strip().casefold().rstrip(".!?")
        return bool(normalized) and normalized not in UNMEASURED_OUTCOME_PLACEHOLDERS
    if isinstance(value, (dict, list, tuple, set)):
        return bool(value)
    return value is not None


def _event_outcome(event):
    """First non-empty measured-follow-up value an event carries."""
    for key in (
        "outcome",
        "impact",
        "measured_impact",
        "measuredImpact",
        "Outcome",
        "Impact",
        "Measured impact",
    ):
        value = event.get(key)
        if _has_outcome(value):
            return value
    return None


def _change_time(entry):
    """When the config change landed; missing dates remain unaged."""
    return _parse_timestamp(entry.get("date") or entry.get("mergedAt"))


def _impact_report(changes, matched_keys, matched_event_details, as_of):
    """Classify matched changes by whether their event carries a follow-up.

    #1339 asks every decision event to be measured later; the epic's
    criterion names the same "after" side. A change inside the 24h review
    window may legitimately be pending, so only older records are stale;
    the caller decides whether stale records are defects.
    """
    as_of = _as_of_timestamp(as_of)
    report = {
        "as_of": as_of.isoformat(),
        "review_window_hours": IMPACT_REVIEW_HOURS,
        "measured": [],
        "pending": [],
        "stale": [],
        "undated": [],
    }
    for index in sorted(matched_keys):
        entry = changes[index]
        details = matched_event_details.get(index, [])
        item = {"entry": index + 1, "change": entry}
        measured = any(_has_outcome(detail.get("outcome")) for detail in details)
        if measured:
            report["measured"].append(item)
            continue
        change_at = _change_time(entry)
        if change_at is None:
            item["reason"] = "change has no date for impact age calculation"
            report["undated"].append(item)
            continue
        if change_at + timedelta(hours=IMPACT_REVIEW_HOURS) <= as_of:
            report["stale"].append(item)
        else:
            report["pending"].append(item)
    return report


def _event_defects(line_no, event):
    """Defect dicts for one parsed event; [] when the event is complete."""
    if event.get("format") == "markdown" and not event.get("match_requires_ref", False):
        # Markdown no-change/process entries do not all use the JSONL schema.
        # They cannot cover a config change, so validate the change-bearing
        # entries against the fields needed for a trustworthy match.
        return []
    defects = []
    for field in REQUIRED_TEXT_FIELDS:
        value = event.get(field)
        if field == "timestamp":
            if not _valid_timestamp(value):
                kind = "missing_timestamp" if not value else "bad_timestamp"
                defects.append(
                    {
                        "line": line_no,
                        "kind": kind,
                        "detail": "timestamp must be ISO-8601",
                    }
                )
        elif not isinstance(value, str) or not value.strip():
            defects.append(
                {
                    "line": line_no,
                    "kind": "missing_" + field,
                    "detail": "event needs a non-empty " + field,
                }
            )
    snapshot = event.get("before_snapshot")
    if not isinstance(snapshot, dict) or not snapshot:
        defects.append(
            {
                "line": line_no,
                "kind": "missing_before_snapshot",
                "detail": "event needs a non-empty before_snapshot "
                "object (quota snapshot before the change)",
            }
        )
    prs, shas = extract_refs(event.get("change"))
    if event.get("match_requires_ref", True) and not (prs or shas):
        defects.append(
            {
                "line": line_no,
                "kind": "unmatchable_change",
                "detail": "change must reference a PR number "
                "(#N or pull/N) or a full commit SHA",
            }
        )
    return defects


def extract_refs(change):
    """(pr_numbers, shas) referenced by a ledger event's change field."""
    if not isinstance(change, str):
        return set(), set()
    return set(int(n) for n in PR_RE.findall(change)), set(SHA_RE.findall(change))


def load_changes(path):
    with open(path, encoding="utf-8") as fh:
        doc = json.load(fh)
    if not isinstance(doc, dict) or not isinstance(doc.get("changes"), list):
        raise ValueError("changes file must be an object with a 'changes' list")
    return doc


def _markdown_events(lines):
    """Normalize steward Markdown entries to the checker's event shape."""
    events = []
    current = None

    def finish():
        if current is None:
            return
        fields = current["fields"]
        before = next(
            (
                fields[name].strip()
                for name in (
                    "Pools before",
                    "Snapshot",
                    "Hub snapshot",
                    "Quota picture",
                )
                if fields.get(name, "").strip()
            ),
            "",
        )
        raw_change = current["fields"].get("Change", "").strip()
        if current["kind"] == "no-change":
            change = "none"
            match_requires_ref = False
        else:
            ref_pattern = re.compile(
                r"(?:\bPR\s*(?:#|/)\d+|pull/\d+|\b[0-9a-f]{40}\b)",
                re.IGNORECASE,
            )
            reference_text = (
                raw_change if ref_pattern.search(raw_change) else current["summary"]
            )
            references = [
                match.group(0) for match in ref_pattern.finditer(reference_text)
            ]
            change = "; ".join(references) if references else "none"
            # A config-change entry without a reference is still a change
            # event and must fail validation; only no-change entries skip it.
            match_requires_ref = True
        rationale = fields.get("Rationale", fields.get("Balance judgment", "")).strip()
        expected = fields.get("Expected effect", "").strip()
        review_by = fields.get("Review-by", "").strip()
        outcome = fields.get(
            "Outcome", fields.get("Impact", fields.get("Measured impact", ""))
        ).strip()
        events.append(
            (
                current["line"],
                {
                    "timestamp": current["timestamp"],
                    "pool": "recorded in ledger snapshot",
                    "change": change,
                    "rationale": rationale or current["summary"],
                    "expected_effect": expected,
                    "window": review_by,
                    "before_snapshot": {"markdown": before} if before else {},
                    "outcome": outcome,
                    "format": "markdown",
                    "match_requires_ref": match_requires_ref,
                },
            )
        )

    for line_no, raw in enumerate(lines, start=1):
        heading = MARKDOWN_HEADING_RE.match(raw.rstrip("\n"))
        if heading:
            finish()
            current = {
                "line": line_no,
                "timestamp": heading.group("timestamp"),
                "kind": heading.group("kind"),
                "summary": heading.group("summary"),
                "fields": {},
            }
            continue
        if current is None:
            continue
        field = MARKDOWN_FIELD_RE.match(raw.rstrip("\n"))
        if field:
            name = field.group("field") or field.group("other")
            current["fields"][name] = field.group("value")
    finish()
    return events


def correlate(ledger_path, changes_path):
    """Report changes bracketed by consecutive ledger observations.

    A unique interval is a review candidate, not a ledger match: the
    surrounding observations do not prove that the recorded snapshot was
    captured for that change. The report preserves both source line numbers
    so a reviewer can inspect the contemporaneous evidence before recording
    an event.
    """
    doc = load_changes(changes_path)
    with open(ledger_path, encoding="utf-8") as fh:
        ledger_text = fh.read()
    lines = ledger_text.splitlines()
    if ledger_path.lower().endswith(".md") or ledger_text.lstrip().startswith(
        "# Pool change-event ledger"
    ):
        events = _markdown_events(lines)
        ledger_format = "markdown"
    else:
        events = []
        invalid_events = []
        ledger_format = "jsonl"
        for line_no, raw in enumerate(lines, start=1):
            if not raw.strip():
                continue
            try:
                event = json.loads(raw)
            except json.JSONDecodeError as exc:
                invalid_events.append({"line": line_no, "error": str(exc)})
                continue
            if isinstance(event, dict):
                events.append((line_no, event))
            else:
                invalid_events.append(
                    {"line": line_no, "error": "event must be a JSON object"}
                )
    if ledger_format == "markdown":
        invalid_events = []

    observations = []
    for line_no, event in events:
        stamp = event.get("timestamp")
        if not _valid_timestamp(stamp):
            continue
        at = _parse_timestamp(stamp)
        observations.append((at, line_no, event))
    observations.sort(key=lambda item: (item[0], item[1]))

    dated_changes = []
    undated_changes = []
    for entry in doc["changes"]:
        if not isinstance(entry, dict):
            undated_changes.append(entry)
            continue
        raw_date = entry.get("date") or entry.get("mergedAt")
        if not _valid_timestamp(raw_date):
            undated_changes.append(entry)
            continue
        dated_changes.append((_parse_timestamp(raw_date), entry))
    dated_changes.sort(key=lambda item: item[0])

    candidates = []
    ambiguous = []
    unbracketed = []
    for change_at, change in dated_changes:
        before = [o for o in observations if o[0] < change_at]
        after = [o for o in observations if o[0] > change_at]
        if not before or not after:
            unbracketed.append(change)
            continue
        prior = before[-1]
        following = after[0]
        interval_changes = [
            entry for at, entry in dated_changes if prior[0] < at < following[0]
        ]
        if len(interval_changes) != 1:
            ambiguous.append(
                {
                    "change": change,
                    "before_line": prior[1],
                    "after_line": following[1],
                    "changes_in_interval": len(interval_changes),
                }
            )
            continue
        snapshot = prior[2].get("before_snapshot")
        if not isinstance(snapshot, dict) or not snapshot:
            unbracketed.append(change)
            continue
        candidates.append(
            {
                "change": change,
                "before_line": prior[1],
                "before_at": prior[2]["timestamp"],
                "before_snapshot": snapshot,
                "after_line": following[1],
                "after_at": following[2]["timestamp"],
                "interval_change_count": 1,
                "review_required": True,
            }
        )

    return {
        "config": doc.get("config", ""),
        "window": doc.get("window", {}),
        "ledger": {"path": ledger_path, "format": ledger_format},
        "total_changes": len(doc["changes"]),
        "dated_changes": len(dated_changes),
        "unique_interval_candidates": candidates,
        "unique_interval_count": len(candidates),
        "ambiguous_intervals": ambiguous,
        "unbracketed_changes": unbracketed,
        "undated_changes": undated_changes,
        "invalid_events": invalid_events,
        "note": "Candidates need human source review and do not count as ledger matches.",
    }


def check(ledger_path, changes_path, require_impact=False, as_of=None):
    """Check the ledger; return the report dict (includes exit_code)."""
    as_of_time = _as_of_timestamp(as_of)
    doc = load_changes(changes_path)
    changes = doc["changes"]
    window = doc.get("window", {})
    config = doc.get("config", "")

    by_pr = {}
    by_sha = {}
    malformed_changes = []
    malformed_change_indices = set()
    for idx, entry in enumerate(changes):
        if not isinstance(entry, dict):
            malformed_change_indices.add(idx)
            malformed_changes.append(
                {
                    "entry": idx + 1,
                    "kind": "malformed_change",
                    "detail": "changes entry must be an object",
                }
            )
            continue
        pr = entry.get("pr")
        if pr is not None:
            if isinstance(pr, int) and not isinstance(pr, bool):
                by_pr.setdefault(pr, idx)
            else:
                malformed_change_indices.add(idx)
                malformed_changes.append(
                    {
                        "entry": idx + 1,
                        "kind": "malformed_change",
                        "field": "pr",
                        "detail": "change PR reference must be an integer or null",
                    }
                )
        sha = entry.get("sha")
        if sha is not None:
            if isinstance(sha, str):
                if sha:
                    by_sha.setdefault(sha, idx)
            else:
                malformed_change_indices.add(idx)
                malformed_changes.append(
                    {
                        "entry": idx + 1,
                        "kind": "malformed_change",
                        "field": "sha",
                        "detail": "change SHA reference must be a string or null",
                    }
                )

    report = {
        "config": config,
        "window": window,
        "ledger": {"path": ledger_path, "missing": False, "events": 0},
        "total_changes": len(changes),
        "matched": 0,
        "matches": [],
        "unmatched": [],
        "defects": malformed_changes,
        "outside_window_events": [],
        "impact": {},
    }

    try:
        with open(ledger_path, encoding="utf-8") as fh:
            ledger_text = fh.read()
    except FileNotFoundError:
        report["ledger"]["missing"] = True
        report["unmatched"] = [
            change
            for index, change in enumerate(changes)
            if isinstance(change, dict) and index not in malformed_change_indices
        ]
        report["impact"] = _impact_report(changes, set(), {}, as_of_time)
        report["exit_code"] = 1 if changes else 0
        return report

    lines = ledger_text.splitlines()
    if ledger_path.lower().endswith(".md") or ledger_text.lstrip().startswith(
        "# Pool change-event ledger"
    ):
        ledger_events = _markdown_events(lines)
        report["ledger"]["format"] = "markdown"
    else:
        ledger_events = []
        report["ledger"]["format"] = "jsonl"
        for line_no, raw in enumerate(lines, start=1):
            if not raw.strip():
                continue
            try:
                event = json.loads(raw)
            except json.JSONDecodeError as exc:
                report["defects"].append(
                    {
                        "line": line_no,
                        "kind": "malformed_event",
                        "detail": "not valid JSON: %s" % exc,
                    }
                )
                continue
            if not isinstance(event, dict):
                report["defects"].append(
                    {
                        "line": line_no,
                        "kind": "malformed_event",
                        "detail": "event must be a JSON object",
                    }
                )
                continue
            ledger_events.append((line_no, event))

    matched_keys = set()
    matches_by_change = {}
    matched_event_details = {}
    for line_no, event in ledger_events:
        report["ledger"]["events"] += 1
        defects = _event_defects(line_no, event)
        report["defects"].extend(defects)
        if defects:
            # An incomplete event is not a ledger event for its change.
            continue
        prs, shas = extract_refs(event["change"])
        matched_indices = set()
        for pr in prs:
            if pr in by_pr:
                matched_indices.add(by_pr[pr])
        for sha in shas:
            if sha in by_sha:
                matched_indices.add(by_sha[sha])
        if matched_indices:
            evidence = {
                "line": line_no,
                "change": event["change"],
                "before_snapshot": event["before_snapshot"],
            }
            for index in matched_indices:
                matched_keys.add(index)
                matches_by_change.setdefault(index, []).append(evidence)
                matched_event_details.setdefault(index, []).append(
                    {"outcome": _event_outcome(event)}
                )
        elif prs or shas:
            report["outside_window_events"].append(
                {"line": line_no, "change": event["change"]}
            )

    report["matched"] = len(matched_keys)
    report["matches"] = [
        {"change": changes[index], "ledger_events": matches_by_change[index]}
        for index in sorted(matches_by_change)
    ]
    report["unmatched"] = [
        c
        for i, c in enumerate(changes)
        if isinstance(c, dict)
        and i not in matched_keys
        and i not in malformed_change_indices
    ]
    impact = _impact_report(changes, matched_keys, matched_event_details, as_of_time)
    report["impact"] = impact
    if require_impact:
        for item in impact["stale"]:
            report["defects"].append(
                {
                    "entry": item["entry"],
                    "kind": "missing_impact_followup",
                    "detail": "matched change has no measured outcome "
                    "%d hours after the change" % IMPACT_REVIEW_HOURS,
                }
            )
        for item in impact["undated"]:
            report["defects"].append(
                {
                    "entry": item["entry"],
                    "kind": "missing_impact_change_date",
                    "detail": "matched change needs a date to audit its follow-up",
                }
            )
    report["exit_code"] = (
        0 if (not report["unmatched"] and not report["defects"]) else 1
    )
    return report


def main(argv=None):
    args = build_parser().parse_args(argv)
    if args.command == "correlate":
        try:
            report = correlate(args.ledger, args.changes)
        except (OSError, ValueError, json.JSONDecodeError) as exc:
            print(
                "change_ledger.py: error: cannot read correlation inputs: %s" % exc,
                file=sys.stderr,
            )
            return 2
        print(json.dumps(report, indent=2))
        print(
            (
                "change-event correlation: %d unique interval candidate(s), "
                "%d ambiguous, %d unbracketed, %d undated; candidates are not ledger matches"
            )
            % (
                report["unique_interval_count"],
                len(report["ambiguous_intervals"]),
                len(report["unbracketed_changes"]),
                len(report["undated_changes"]),
            ),
            file=sys.stderr,
        )
        return 0
    if args.command == "check":
        try:
            report = check(
                args.ledger,
                args.changes,
                require_impact=args.require_impact,
                as_of=args.as_of,
            )
        except (OSError, ValueError, json.JSONDecodeError) as exc:
            print(
                "change_ledger.py: error: cannot check %s against %s: %s"
                % (args.ledger, args.changes, exc),
                file=sys.stderr,
            )
            return 2
        print(json.dumps(report, indent=2))
        print(
            "change-event ledger: %d/%d config changes matched, "
            "%d defective event(s), %d event(s) outside the window, "
            "%d matched change(s) without a measured follow-up"
            % (
                report["matched"],
                report["total_changes"],
                len(report["defects"]),
                len(report["outside_window_events"]),
                len(report["impact"]["pending"])
                + len(report["impact"]["stale"])
                + len(report["impact"]["undated"]),
            ),
            file=sys.stderr,
        )
        return report["exit_code"]
    return 2


if __name__ == "__main__":
    sys.exit(main())
