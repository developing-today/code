#!/usr/bin/env python3
"""Render a drift-census JSON report as a #14134 issue comment (#14134 U1 slice 2).

Argument contract (#3352): this script declares its whole command line —
`--report PATH` (a `drift-census.py --format json` document; `-` reads
stdin), `--run-url URL` (optional workflow-run link for the footer) and
`--issue N` (default 14134; informational only — this script never posts,
the scheduled workflow does). It parses strictly against that declaration
before any work. Anything unaccounted for is a usage error with exit 2.

Oracle: `scripts/drift-census.py` `summary()` — `silent` true means every
row is converged or pending (normal lag), so the run stays silent: this
script prints nothing. Anything else is the report: a concise markdown
body with the counts, the `needs_you` services, and one line per
held/drifted row.

Read-only: this module formats text only. It opens the report for
reading, never writes, never shells out, never touches the
network. `test_drift_census_report.py` asserts none is introduced.
"""

from __future__ import annotations

import argparse
import json
import math
import sys

ISSUE = 14134
ATTENTION = ("held", "drifted")


STATES = ("converged", "pending", "held", "drifted")


def _clean_line(value) -> bool:
    return (
        isinstance(value, str)
        and bool(value)
        and value == value.strip()
        and all(ord(ch) >= 0x20 and ord(ch) != 0x7F for ch in value)
    )


def load_report(text: str) -> dict:
    """A drift-census report, shape- and consistency-checked (#23871).

    Oracle: `scripts/drift-census.py` `summary()` — total is the row
    count, counts tally row states, needs_you names the held/drifted
    services, and silent is exactly "needs_you is empty". A garbled
    report must be a report error, never silence: `"silent": "false"`
    (a string) previously printed nothing and exited 0.
    """
    try:
        report = json.loads(text)
    except json.JSONDecodeError as e:
        raise ValueError(f"not a drift-census JSON report: {e}") from e
    if not isinstance(report, dict):
        raise ValueError("not a drift-census JSON report: top level is not an object")
    for key in ("total", "counts", "silent", "needs_you", "rows"):
        if key not in report:
            raise ValueError(f"not a drift-census JSON report: missing {key!r}")
    if type(report["silent"]) is not bool:
        raise ValueError("not a drift-census JSON report: 'silent' is not a boolean")
    if type(report["total"]) is not int or report["total"] < 0:
        raise ValueError("not a drift-census JSON report: 'total' is not a count")
    counts = report["counts"]
    if (
        not isinstance(counts, dict)
        or set(counts) != set(STATES)
        or any(type(counts[state]) is not int or counts[state] < 0 for state in STATES)
    ):
        raise ValueError(
            "not a drift-census JSON report: 'counts' is not a state tally"
        )
    rows = report["rows"]
    if not isinstance(rows, list):
        raise ValueError("not a drift-census JSON report: 'rows' is not a list")
    for row in rows:
        if not isinstance(row, dict):
            raise ValueError("not a drift-census JSON report: a row is not an object")
        for key in ("plane", "service", "state"):
            if not _clean_line(row.get(key)):
                raise ValueError(
                    f"not a drift-census JSON report: row {key!r} is not one clean line"
                )
        # pinned/running may be "" (classify() treats an empty running
        # version as drifted), but never a forged extra line.
        for key in ("pinned", "running"):
            if row.get(key) != "" and not _clean_line(row.get(key)):
                raise ValueError(
                    f"not a drift-census JSON report: row {key!r} is not one clean line"
                )
        if row["state"] not in STATES:
            raise ValueError("not a drift-census JSON report: row state is unknown")
        lag = row.get("lag_s")
        if lag is not None and (
            type(lag) not in (int, float) or not math.isfinite(lag) or lag < 0
        ):
            raise ValueError("not a drift-census JSON report: 'lag_s' is not a lag")
        reason = row.get("reason", "")
        if not isinstance(reason, str) or any(
            ord(ch) < 0x20 or ord(ch) == 0x7F for ch in reason
        ):
            raise ValueError("not a drift-census JSON report: 'reason' is not one line")
    if report["total"] != len(rows):
        raise ValueError("not a drift-census JSON report: 'total' is not the row count")
    tally = {state: sum(1 for r in rows if r["state"] == state) for state in STATES}
    if counts != tally:
        raise ValueError("not a drift-census JSON report: 'counts' does not tally rows")
    needs_you = [r["service"] for r in rows if r["state"] in ATTENTION]
    if report["needs_you"] != needs_you:
        raise ValueError(
            "not a drift-census JSON report: 'needs_you' does not name rows"
        )
    if report["silent"] != (not needs_you):
        raise ValueError("not a drift-census JSON report: 'silent' disagrees with rows")
    return report


def render_markdown(report: dict, run_url: str | None) -> str:
    """Concise issue body for a non-silent census, or '' when silent."""
    if report["silent"]:
        return ""
    counts = report["counts"]
    attention = [r for r in report["rows"] if r.get("state") in ATTENTION]
    lines = [
        f"## drift census: {len(report['needs_you'])} of {report['total']} "
        f"rows need you "
        f"(held={counts.get('held', 0)}, drifted={counts.get('drifted', 0)})",
        "",
    ]
    for row in attention:
        lag = "?" if row.get("lag_s") is None else f"{row['lag_s']}s"
        line = (
            f"- `{row['plane']}/{row['service']}`: {row['state']} — "
            f"pinned={row['pinned']} running={row['running']} lag={lag}"
        )
        if row.get("reason"):
            line += f" ({row['reason']})"
        lines.append(line)
    lines += [
        "",
        f"Full counts: {', '.join(f'{k}={counts.get(k, 0)}' for k in ('converged', 'pending', 'held', 'drifted'))}.",
    ]
    if run_url:
        lines.append(f"Census run: {run_url}")
    lines.append(
        "Read-only census; it never fixes (§4 of the design). "
        "Converged runs stay silent."
    )
    return "\n".join(lines) + "\n"


class StoreOnce(argparse.Action):
    """Refuse a repeated option instead of last-wins (#23871)."""

    def __call__(self, parser, namespace, values, option_string=None):
        if getattr(namespace, f"_seen_{self.dest}", False):
            parser.error(f"duplicate option: {option_string}")
        setattr(namespace, f"_seen_{self.dest}", True)
        setattr(namespace, self.dest, values)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Render a drift-census JSON report as a #14134 comment body.",
        allow_abbrev=False,
    )
    parser.add_argument(
        "--report",
        required=True,
        action=StoreOnce,
        help="census --format json document, or - for stdin",
    )
    parser.add_argument(
        "--run-url",
        default=None,
        action=StoreOnce,
        help="workflow run link for the footer",
    )
    parser.add_argument(
        "--issue",
        type=int,
        action=StoreOnce,
        default=ISSUE,
        help="issue the workflow posts to (default 14134)",
    )
    args = parser.parse_args(argv)

    if args.issue <= 0:
        print("drift-census-report: --issue must be positive", file=sys.stderr)
        return 2
    if args.run_url is not None and not _clean_line(args.run_url):
        print("drift-census-report: --run-url is not one clean line", file=sys.stderr)
        return 2
    if args.report == "-":
        text = sys.stdin.read()
    else:
        try:
            with open(args.report, encoding="utf-8") as f:
                text = f.read()
        except OSError as e:
            print(
                f"drift-census-report: cannot read {args.report}: {e}", file=sys.stderr
            )
            return 2
    try:
        report = load_report(text)
    except ValueError as e:
        print(f"drift-census-report: {e}", file=sys.stderr)
        return 1
    body = render_markdown(report, args.run_url)
    if body:
        sys.stdout.write(body)
    return 0


if __name__ == "__main__":
    sys.exit(main())
