#!/usr/bin/env python3
"""Daily driver for the plan reconciliation diff (#1270).

Runs reconcile.py's three-leg diff (plan store / tracker plan-facts /
measured snapshot) once and appends ONE dated entry to the stewardship
reconciliation log beside the registry:

  - findings  -> the dated findings list (mismatches only, each naming
                 the winning source per the evidence rules),
  - no-drift  -> an explicit no-drift entry (never a silent empty day),
  - FAILURE   -> the missing-plan-store failure entry (ruling
                 2026-11-16: a missing store is a failure, not an
                 empty plan set), and the process exits 2 so the
                 calling timer unit records a failed run,
  - unreadable tracker/measured input -> a dated ERROR entry, exit 3.

The driver never edits any source leg: corrections flow through the
normal edit/PR paths with the log entry (the diff) attached.

Operator script argument contract (#3352): the whole command line is
declared below and parsed strictly (argparse) BEFORE any file is read
or written; an undeclared argument is a usage error and nothing runs.

Exit codes: 0 = entry appended (findings or no-drift); 2 = missing
plan store (failure entry appended); 3 = unreadable input (error
entry appended).
"""

import argparse
import datetime
import importlib.util
import sys
from pathlib import Path

_HERE = Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location("reconcile", _HERE / "reconcile.py")
reconcile = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(reconcile)


def format_finding(f):
    if f["field"] == "presence":
        return f"- {f['plan']} · presence: {f['detail']} — winner: {f['winner']}"
    if "values" in f:
        vals = ", ".join(f"{k}={v}" for k, v in f["values"].items())
        return f"- {f['plan']} · {f['field']}: {vals} — winner: {f['winner']}"
    return (
        f"- {f['plan']} · {f['field']}: {f.get('detail', '')} — winner: {f['winner']}"
    )


def format_entry(date, result, legs, findings):
    lines = [f"## {date} — plan reconciliation (#1270)"]
    if legs is not None:
        lines.append(
            "- Legs: plan-store {} / tracker {} / measured {}".format(
                legs["plan-store"], legs["tracker"], legs["measured"]
            )
        )
    if result == "no-drift":
        lines.append(
            "- Result: no-drift — plan-store, tracker and measured agree "
            "on every compared field."
        )
    elif result == "FAILURE":
        lines.append("- Result: FAILURE")
        lines.extend(format_finding(f) for f in findings)
    elif result == "ERROR":
        lines.append("- Result: ERROR — a reconciliation input was unreadable.")
        lines.extend(f"- {f}" for f in findings)
    else:
        lines.append(f"- Result: findings ({len(findings)})")
        lines.extend(format_finding(f) for f in findings)
    lines.append(
        "- No source leg was edited; corrections flow through the normal "
        "edit/PR paths with this diff attached."
    )
    return "\n".join(lines) + "\n"


def append_entry(log_path, entry):
    p = Path(log_path)
    p.parent.mkdir(parents=True, exist_ok=True)
    with p.open("a") as fh:
        fh.write(entry)


def main(argv=None):
    ap = argparse.ArgumentParser(
        description="Daily plan reconciliation diff driver (#1270)"
    )
    ap.add_argument("--store", required=True, help="opencode plans.json path")
    ap.add_argument("--tracker", required=True, help="provider-quota-registry.md path")
    ap.add_argument(
        "--measured", required=True, help="provider-usage-snapshot.json path"
    )
    ap.add_argument(
        "--log", required=True, help="reconciliation log to append the dated entry to"
    )
    ap.add_argument(
        "--date",
        default=None,
        help="entry date YYYY-MM-DD (default: today, local time)",
    )
    a = ap.parse_args(argv)

    date = a.date or datetime.date.today().isoformat()

    store = reconcile.load_store(a.store)
    if store is None:
        findings = [
            {
                "plan": "*",
                "field": "plan-store",
                "detail": f"plan store missing at {a.store} — failure, not an empty plan set (ruling 2026-11-16)",
                "winner": None,
            }
        ]
        entry = format_entry(date, "FAILURE", None, findings)
        append_entry(a.log, entry)
        print(entry, end="")
        return 2
    try:
        tracker = reconcile.load_tracker(a.tracker)
        measured = reconcile.load_measured(a.measured)
    except Exception as e:
        entry = format_entry(date, "ERROR", None, [f"unreadable input: {e}"])
        append_entry(a.log, entry)
        print(entry, end="")
        return 3

    findings = reconcile.diff(store, tracker, measured)
    legs = {
        "plan-store": len(store),
        "tracker": len(tracker),
        "measured": len(measured),
    }
    result = "findings" if findings else "no-drift"
    entry = format_entry(date, result, legs, findings)
    append_entry(a.log, entry)
    print(entry, end="")
    return 0


if __name__ == "__main__":
    sys.exit(main())
