#!/usr/bin/env python3
"""babysitter-report.py - per-pool report over claimant fire logs (#1234).

The epic's third acceptance criterion asks for a week of babysitter
reports showing, per pool: sessions run, landed rate, Frontier
escalations with reasons, and quota burn per landed task. The
numbers live in the claimant's fire log (`fires.jsonl`), whose
`babysitter` and `nudges` keys are documented in babysitter.py and
nudges.py; this tool reads them and prints one row per pool. It
measures only what the logs carry - no queue, server or network
read - so the report is a function of recorded evidence.

Report (`babysitter-report:v1`) has two sections because the log
carries two identities:

`pools` - rows keyed by the routed pool in the session's
`provider/model` display (`opencode-route/workhorse`,
`opencode-route/specialist`, ...), so each tier is its own row:
- `sessions_run`: distinct session ids last observed on the pool.
- `landed`: sessions whose LAST verdict is `done-unreported` with
  `harvest_ready` true - the round's own harvest signal, so a
  final verdict from a later fire overrides an earlier one.
- `landed_rate`: landed / sessions_run (null when nothing ran).
- `done_unreported`: last-verdict `done-unreported` regardless of
  harvest readiness. `final_verdicts` breaks the pool's sessions down
  by their last verdict, so a `landed: 0` row is readable: `idle`
  means finished but unbound (nothing to harvest), not "produced
  nothing". `escalations` counts applied stall `escalate`
  actions (an unapplied action is not an intervention, nudges.py);
  `escalation_stall_reasons` carries the same-fire stall context, not
  a claimed route cause. `frontier_escalations` counts observed
  session transitions into a display containing `frontier`; the logs
  carry no explicit routing cause, so a missing reason reads
  `not-recorded` rather than being inferred.

`providers` - rows keyed by the provider half, which is what the
round's quota summary measures:
- `walled_fires`: fires where the provider read walled (from the
  round's `pools` summary).
- `percent_first` / `percent_last`: the provider's measurement in the
  first and last fire that carried one; `burn_percent` =
  last - first (never negative). `landed` sums the provider's pools'
  landed sessions; `burn_per_landed` = burn / landed (null when
  nothing landed - a burn with no landing is reported, not divided
  by zero).

Fail-closed rules, matching the claimant's house style:
- lines that are not JSON objects are counted in `skipped_lines` and
  never verdicted; a log that is entirely unreadable is a usage
  error (exit 2), never an empty report;
- a fire with no readable `babysitter` record contributes no
  sessions; a fire whose round errored is counted in `error_fires`;
- a session whose pool cannot be read from `provider/model` is
  named in `unattributed` and excluded from pool rows, never
  guessed into one.

Operator script argument contract (#3352): the whole command line is
    babysitter-report.py [--format text|json] [--since ISO] [--until ISO] <file> [<file> ...]
`--since` / `--until` bound the fire `timestamp` (ISO-8601, inclusive
lower / exclusive upper); files are read line by line, `-` reads
stdin. Anything else is a usage error (exit 2) before any fire is
counted. Exit status: 0 on a computed report (zero fires is a valid,
countable week), 2 on usage or unreadable input.
"""

import json
import sys
from datetime import datetime, timezone

REPORT_FORMAT = "babysitter-report:v1"
USAGE = (
    "usage: babysitter-report.py [--format text|json] "
    "[--since ISO] [--until ISO] <file> [<file> ...]"
)


def parse_args(argv):
    fmt = "text"
    since = None
    until = None
    files = []
    i = 0
    while i < len(argv):
        arg = argv[i]
        if arg == "--format":
            i += 1
            if i >= len(argv) or argv[i] not in ("text", "json"):
                raise ValueError(USAGE)
            fmt = argv[i]
        elif arg in ("--since", "--until"):
            i += 1
            if i >= len(argv) or not argv[i]:
                raise ValueError(USAGE)
            if arg == "--since":
                since = _iso_ms(argv[i])
            else:
                until = _iso_ms(argv[i])
        elif arg.startswith("-") and arg != "-":
            raise ValueError(USAGE)
        else:
            files.append(arg)
        i += 1
    if not files:
        raise ValueError(USAGE)
    return fmt, since, until, files


def _iso_ms(text):
    """ISO-8601 (or a bare epoch-ms integer) as milliseconds; a
    value that does not parse is a usage error, never a silent
    unbounded window."""
    try:
        return int(text)
    except ValueError:
        pass
    value = text.strip().replace("Z", "+00:00")
    try:
        dt = datetime.fromisoformat(value)
    except ValueError:
        raise ValueError(f"{USAGE}: not an ISO-8601 instant: {text}")
    if dt.tzinfo is None:
        dt = dt.replace(tzinfo=timezone.utc)
    return int(dt.timestamp() * 1000)


def _fire_ms(entry):
    """The fire's `timestamp` in ms, or None when unreadable."""
    raw = entry.get("timestamp")
    if not isinstance(raw, str):
        return None
    try:
        return _iso_ms(raw)
    except ValueError:
        return None


def _provider_of(pool):
    """Provider half of a `provider/model` pool display; the whole
    display when it carries no model half."""
    return pool.split("/", 1)[0] if "/" in pool else pool


def _num(value):
    return (
        value
        if isinstance(value, (int, float)) and not isinstance(value, bool)
        else None
    )


def _pool_row(report, pool):
    return report["pools"].setdefault(
        pool,
        {
            "sessions": {},
            "escalations": 0,
            "escalation_stall_reasons": {},
            "frontier_escalations": 0,
            "frontier_escalation_reasons": {},
        },
    )


def _provider_row(report, provider):
    return report["providers"].setdefault(
        provider,
        {"walled_fires": 0, "percent_first": None, "percent_last": None},
    )


def _round_entries(entry):
    """(verdicts, pools) from a fire's `babysitter` record, or
    (None, None) when the round is absent, errored, or malformed."""
    record = entry.get("babysitter")
    if not isinstance(record, dict) or record.get("error"):
        return None, None
    verdicts = record.get("verdicts")
    if not isinstance(verdicts, dict):
        return None, None
    pools = record.get("pools") if isinstance(record.get("pools"), dict) else {}
    return verdicts, pools


def _applied_escalations(entry):
    """session_id -> True for applied `escalate` actions, from the
    fire's `nudges` record (#1187: only applied actuations count)."""
    record = entry.get("nudges")
    if not isinstance(record, dict):
        return set()
    actions = record.get("actions")
    if not isinstance(actions, list):
        return set()
    out = set()
    for action in actions:
        if not isinstance(action, dict):
            continue
        if action.get("kind") != "escalate" or not action.get("applied"):
            continue
        sid = action.get("session_id")
        if isinstance(sid, str) and sid:
            out.add(sid)
    return out


def summarize(entries, *, since_ms=None, until_ms=None):
    """Report for an iterable of parsed fire-log entries.

    Two sections, because the log carries two identities:

    - `pools`: the routed pool a session ran on, keyed by the
      verdict's full `provider/model` display. Route sessions read
      `opencode-route/workhorse`, `opencode-route/specialist`, and so
      on, so each tier keeps its own row instead of being merged into
      one route package. Sessions, landed rate, stall escalations and
      Frontier transitions are counted here.
    - `providers`: the provider half, which is the key the round's
      quota summary uses for its `percent` measurement. Quota burn and
      walled fires are counted here; `landed` is the sum of the
      provider's pools' landed sessions, so `burn_per_landed` divides
      that provider's quota burn by the tasks that landed on it.

    A session keeps its LAST verdict (fires arrive in log order), so
    landed measures final state; a session observed on a new pool
    leaves the old pool's session set rather than being counted twice.
    """
    report = {
        "format": REPORT_FORMAT,
        "fires": 0,
        "skipped_lines": 0,
        "out_of_window": 0,
        "error_fires": 0,
        "unattributed": {},
        "pools": {},
        "providers": {},
    }
    sessions = {}
    seen_display = {}

    for entry in entries:
        if not isinstance(entry, dict):
            report["skipped_lines"] += 1
            continue
        at = _fire_ms(entry)
        if since_ms is not None and (at is None or at < since_ms):
            report["out_of_window"] += 1
            continue
        if until_ms is not None and (at is None or at >= until_ms):
            report["out_of_window"] += 1
            continue
        verdicts, pools = _round_entries(entry)
        if verdicts is None:
            if isinstance(entry.get("babysitter"), dict):
                report["error_fires"] += 1
            continue
        report["fires"] += 1
        escalated = _applied_escalations(entry)

        for provider, p in pools.items():
            if not isinstance(provider, str) or not provider:
                continue
            if not isinstance(p, dict):
                continue
            row = _provider_row(report, provider)
            if bool(p.get("walled")):
                row["walled_fires"] += 1
            percent = _num(p.get("percent"))
            if percent is not None:
                if row["percent_first"] is None:
                    row["percent_first"] = percent
                row["percent_last"] = percent

        for sid, verdict in verdicts.items():
            if not isinstance(sid, str) or not sid:
                report["skipped_lines"] += 1
                continue
            if not isinstance(verdict, dict):
                report["skipped_lines"] += 1
                continue
            display = verdict.get("pool")
            if not isinstance(display, str) or not display:
                report["unattributed"][sid] = verdict.get("verdict")
                continue
            pool_row = _pool_row(report, display)
            prior_display = seen_display.get(sid)
            model = display.split("/", 1)[1] if "/" in display else display
            prior_model = (
                (
                    prior_display.split("/", 1)[1]
                    if "/" in prior_display
                    else prior_display
                )
                if isinstance(prior_display, str)
                else ""
            )
            if (
                "frontier" in model.casefold()
                and prior_display is not None
                and "frontier" not in prior_model.casefold()
            ):
                pool_row["frontier_escalations"] += 1
                reason = verdict.get("escalation_reason") or verdict.get("route_reason")
                reason = (
                    reason if isinstance(reason, str) and reason else "not-recorded"
                )
                pool_row["frontier_escalation_reasons"][reason] = (
                    pool_row["frontier_escalation_reasons"].get(reason, 0) + 1
                )
            seen_display[sid] = display
            prior_pool = sessions.get(sid, {}).get("pool")
            if prior_pool and prior_pool != display:
                old = report["pools"].get(prior_pool)
                if old:
                    old["sessions"].pop(sid, None)
            sessions[sid] = {
                "pool": display,
                "verdict": verdict.get("verdict"),
                "harvest_ready": verdict.get("harvest_ready"),
            }
            pool_row["sessions"][sid] = True
            if sid in escalated:
                pool_row["escalations"] += 1
                reason = verdict.get("reason")
                if isinstance(reason, str) and reason:
                    pool_row["escalation_stall_reasons"][reason] = (
                        pool_row["escalation_stall_reasons"].get(reason, 0) + 1
                    )

    landed_by_provider = {}
    out_pools = {}
    for pool, row in sorted(report["pools"].items()):
        sids = row["sessions"]
        ran = len(sids)
        state = [sessions[s] for s in sids]
        landed = sum(
            1
            for s in state
            if s.get("verdict") == "done-unreported" and s.get("harvest_ready") is True
        )
        done_unreported = sum(1 for s in state if s.get("verdict") == "done-unreported")
        stalled_final = sum(1 for s in state if s.get("verdict") == "stalled")
        provider = _provider_of(pool)
        landed_by_provider[provider] = landed_by_provider.get(provider, 0) + landed
        final_verdicts = {}
        for s in state:
            verdict = s.get("verdict")
            if isinstance(verdict, str) and verdict:
                final_verdicts[verdict] = final_verdicts.get(verdict, 0) + 1
        out_pools[pool] = {
            "provider": provider,
            "sessions_run": ran,
            "landed": landed,
            "landed_rate": (landed / ran) if ran else None,
            "final_verdicts": dict(sorted(final_verdicts.items())),
            "done_unreported": done_unreported,
            "stalled_final": stalled_final,
            "escalations": row["escalations"],
            "escalation_stall_reasons": dict(
                sorted(row["escalation_stall_reasons"].items())
            ),
            "frontier_escalations": row["frontier_escalations"],
            "frontier_escalation_reasons": dict(
                sorted(row["frontier_escalation_reasons"].items())
            ),
        }
    report["pools"] = out_pools

    out_providers = {}
    for provider, row in sorted(report["providers"].items()):
        first = row["percent_first"]
        last = row["percent_last"]
        burn = None
        if isinstance(first, (int, float)) and isinstance(last, (int, float)):
            burn = max(last - first, 0)
        landed = landed_by_provider.get(provider, 0)
        out_providers[provider] = {
            "landed": landed,
            "walled_fires": row["walled_fires"],
            "percent_first": first,
            "percent_last": last,
            "burn_percent": burn,
            "burn_per_landed": (burn / landed)
            if (burn is not None and landed)
            else None,
        }
    report["providers"] = out_providers
    return report


def iter_entries(sources, malformed_count):
    """Yield parsed fire objects without retaining the multi-GB log.

    `malformed_count` is a one-item list updated as lines are read.
    Unreadable input raises OSError to the caller.
    """
    for source in sources:
        for line in source:
            text = line.strip()
            if not text:
                continue
            try:
                data = json.loads(text)
            except ValueError:
                malformed_count[0] += 1
                continue
            if not isinstance(data, dict):
                malformed_count[0] += 1
                continue
            yield data


def read_entries(sources):
    """Small-fixture helper returning parsed entries and malformed count."""
    malformed_count = [0]
    entries = list(iter_entries(sources, malformed_count))
    return entries, malformed_count[0]


def render_text(report):
    lines = [
        f"{REPORT_FORMAT}: {report['fires']} fire(s), "
        f"{len(report['pools'])} pool(s), {len(report['providers'])} provider(s), "
        f"{report['skipped_lines']} skipped line(s), "
        f"{report['error_fires']} error fire(s), "
        f"{len(report['unattributed'])} unattributed session(s)"
    ]
    lines.append("pools:")
    for pool, row in report["pools"].items():
        rate = row["landed_rate"]
        rate_text = "n/a" if rate is None else f"{rate:.2f}"
        lines.append(
            f"  {pool}: sessions {row['sessions_run']}, "
            f"landed {row['landed']} ({rate_text}), "
            f"done-unreported {row['done_unreported']}, "
            f"stalled-final {row['stalled_final']}, "
            f"Frontier transitions {row['frontier_escalations']}, "
            f"stall escalations {row['escalations']}, "
            f"final verdicts {row['final_verdicts']}"
        )
        for reason, count in row["frontier_escalation_reasons"].items():
            lines.append(f"    Frontier transition: {reason} ({count})")
        for reason, count in row["escalation_stall_reasons"].items():
            lines.append(f"    stall escalation context: {reason} ({count})")
    lines.append("providers (quota):")
    for provider, row in report["providers"].items():
        burn = row["burn_percent"]
        burn_text = "n/a" if burn is None else f"{burn:g}%"
        per_landed = row["burn_per_landed"]
        per_landed_text = "n/a" if per_landed is None else f"{per_landed:.2f}%"
        lines.append(
            f"  {provider}: landed {row['landed']}, "
            f"walled fires {row['walled_fires']}, "
            f"burn {burn_text} ({per_landed_text}/landed)"
        )
    return "\n".join(lines)


def main(argv):
    try:
        fmt, since_ms, until_ms, files = parse_args(argv)
    except ValueError as exc:
        print(str(exc), file=sys.stderr)
        return 2
    sources = []
    try:
        for path in files:
            if path == "-":
                sources.append(sys.stdin)
            else:
                sources.append(open(path, encoding="utf-8"))
    except OSError as exc:
        print(f"unreadable input {path}: {exc}", file=sys.stderr)
        return 2
    malformed = [0]
    try:
        report = summarize(
            iter_entries(sources, malformed), since_ms=since_ms, until_ms=until_ms
        )
    except OSError as exc:
        print(f"unreadable input: {exc}", file=sys.stderr)
        return 2
    finally:
        for source in sources:
            if source is not sys.stdin:
                source.close()
    report["skipped_lines"] = malformed[0]
    if fmt == "json":
        print(json.dumps(report, indent=2, sort_keys=True))
    else:
        print(render_text(report))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
