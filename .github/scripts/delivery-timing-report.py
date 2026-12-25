#!/usr/bin/env python3
"""delivery-timing-report.py — Structured timing and evidence summary for fleet-delivery.yml.

Command-line contract (#3352):
  Every argument is declared and validated with allow_abbrev=False before any
  file read or write. Unknown flags, duplicate flags, stray positionals, or
  invalid values exit 2.

Exit codes:
  0  report generated successfully
  2  usage / argument / unreadable input error

Design:
  - Separates queue delay (event -> gate start + runner wait), build time,
    test time, deploy (promote) time, and live verify time. Never collapses
    them into a single opaque duration.
  - Classifies job names against the E2E evidence contract prefixes:
      gate: | plan: | build: | test: | promote: | verify: | record:
    Unclassified jobs are reported explicitly rather than silently dropped.
  - Emits `fleet-delivery-timings/v1` JSON plus a Markdown table summary and
    optional `run-manifest.json` containing the job graph (`needs`).
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import re
import sys
from pathlib import Path
from typing import Any

HEX40_RE = re.compile(r"^[0-9a-f]{40}$")
JOB_BUCKET_PREFIXES = (
    ("gate:", "gate"),
    ("plan:", "plan"),
    ("build:", "build"),
    ("test:", "test"),
    ("promote:", "deploy"),
    ("verify:", "verify"),
    ("record:", "record"),
)


def _fail_usage(msg: str) -> None:
    print(f"delivery-timing-report: usage error: {msg}", file=sys.stderr)
    sys.exit(2)


class _StrictArgumentParser(argparse.ArgumentParser):
    def error(self, message: str) -> None:  # type: ignore[override]
        _fail_usage(message)


class _SingleValueAction(argparse.Action):
    def __call__(self, parser, namespace, values, option_string=None):  # type: ignore[override]
        seen = getattr(namespace, "_seen_opts", set())
        if option_string in seen:
            _fail_usage(f"duplicate option: {option_string}")
        seen.add(option_string)
        setattr(namespace, "_seen_opts", seen)
        setattr(namespace, self.dest, values)


def parse_iso8601(raw: str, label: str) -> dt.datetime:
    value = raw.strip()
    if value.endswith("Z"):
        value = value[:-1] + "+00:00"
    try:
        parsed = dt.datetime.fromisoformat(value)
    except ValueError as exc:
        _fail_usage(f"{label} is not valid ISO-8601 ({raw!r}): {exc}")
    if parsed.tzinfo is None:
        parsed = parsed.replace(tzinfo=dt.timezone.utc)
    return parsed.astimezone(dt.timezone.utc)


def format_iso8601(ts: dt.datetime) -> str:
    return ts.astimezone(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def classify_job(name: str) -> str | None:
    stripped = name.strip()
    for prefix, bucket in JOB_BUCKET_PREFIXES:
        if stripped.startswith(prefix):
            return bucket
    return None


def parse_nonneg_int(raw: str, label: str) -> int:
    s = raw.strip()
    if not re.fullmatch(r"[0-9]+", s):
        _fail_usage(f"{label} must be a non-negative integer (got {raw!r})")
    return int(s)


def load_json_file(path: str, label: str) -> Any:
    p = Path(path)
    if not p.is_file():
        _fail_usage(f"{label} is not a readable file: {path!r}")
    try:
        return json.loads(p.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        _fail_usage(f"failed to parse {label} ({path!r}): {exc}")


def build_parser() -> _StrictArgumentParser:
    parser = _StrictArgumentParser(
        prog="delivery-timing-report.py",
        allow_abbrev=False,
        description="Emit fleet-delivery-timings/v1 JSON and markdown summary.",
    )
    parser.add_argument("--run-id", required=True, action=_SingleValueAction)
    parser.add_argument("--run-attempt", default="1", action=_SingleValueAction)
    parser.add_argument("--batch-id", required=True, action=_SingleValueAction)
    parser.add_argument("--batch-sha", required=True, action=_SingleValueAction)
    parser.add_argument("--event-timestamp", default="", action=_SingleValueAction)
    parser.add_argument("--gate-started-at", default="", action=_SingleValueAction)
    parser.add_argument("--queue-delay-s", default="", action=_SingleValueAction)
    parser.add_argument("--jobs-json", default="", action=_SingleValueAction)
    parser.add_argument("--unit-results-dir", default="", action=_SingleValueAction)
    parser.add_argument("--plan-json", default="", action=_SingleValueAction)
    parser.add_argument("--bootstrap-json", default="", action=_SingleValueAction)
    parser.add_argument("--out-json", required=True, action=_SingleValueAction)
    parser.add_argument("--out-manifest", default="", action=_SingleValueAction)
    parser.add_argument("--step-summary", default="", action=_SingleValueAction)
    parser.add_argument("--sla-seconds", default="900", action=_SingleValueAction)
    parser.add_argument("--now", default="", action=_SingleValueAction)
    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)

    run_id = args.run_id.strip()
    if not run_id:
        _fail_usage("--run-id must not be empty")
    run_attempt = parse_nonneg_int(args.run_attempt, "--run-attempt")
    if run_attempt < 1:
        _fail_usage("--run-attempt must be >= 1")

    batch_id = args.batch_id.strip()
    if not batch_id:
        _fail_usage("--batch-id must not be empty")

    batch_sha = args.batch_sha.strip().lower()
    if not HEX40_RE.match(batch_sha):
        _fail_usage(f"--batch-sha must be 40-hex (got {args.batch_sha!r})")

    sla_seconds = parse_nonneg_int(args.sla_seconds, "--sla-seconds")
    if sla_seconds < 1:
        _fail_usage("--sla-seconds must be >= 1")

    now_dt = (
        parse_iso8601(args.now, "--now")
        if args.now.strip()
        else dt.datetime.now(tz=dt.timezone.utc)
    )
    event_dt = (
        parse_iso8601(args.event_timestamp, "--event-timestamp")
        if args.event_timestamp.strip()
        else None
    )
    gate_dt = (
        parse_iso8601(args.gate_started_at, "--gate-started-at")
        if args.gate_started_at.strip()
        else None
    )

    queue_delay_s: int | None = None
    if args.queue_delay_s.strip():
        queue_delay_s = parse_nonneg_int(args.queue_delay_s, "--queue-delay-s")
    elif event_dt is not None and gate_dt is not None:
        queue_delay_s = max(0, int((gate_dt - event_dt).total_seconds()))

    # Load optional inputs.
    plan_data = (
        load_json_file(args.plan_json, "--plan-json")
        if args.plan_json.strip()
        else None
    )
    bootstrap_data = (
        load_json_file(args.bootstrap_json, "--bootstrap-json")
        if args.bootstrap_json.strip()
        else None
    )

    job_queue_s = 0
    buckets: dict[str, int] = {
        "gate": 0,
        "plan": 0,
        "build": 0,
        "test": 0,
        "deploy": 0,
        "verify": 0,
        "record": 0,
    }
    unclassified_jobs: list[str] = []
    manifest_jobs: list[dict[str, Any]] = []
    min_created: dt.datetime | None = None
    max_completed: dt.datetime | None = None

    if args.jobs_json.strip():
        jobs_payload = load_json_file(args.jobs_json, "--jobs-json")
        if isinstance(jobs_payload, dict) and isinstance(
            jobs_payload.get("jobs"), list
        ):
            jobs_list = jobs_payload["jobs"]
        elif isinstance(jobs_payload, list):
            jobs_list = jobs_payload
        else:
            _fail_usage(
                "--jobs-json must be a JSON array or object containing 'jobs' array"
            )
        for job in jobs_list:
            if not isinstance(job, dict):
                continue
            name = str(job.get("name", ""))
            runner_id = job.get("runner_id")
            needs = job.get("needs", [])
            manifest_jobs.append(
                {
                    "id": job.get("id"),
                    "name": name,
                    "needs": needs if isinstance(needs, list) else [],
                    "conclusion": job.get("conclusion", ""),
                }
            )
            if runner_id is None and job.get("conclusion") == "skipped":
                continue
            created_raw = job.get("created_at")
            started_raw = job.get("started_at")
            completed_raw = job.get("completed_at")
            if isinstance(created_raw, str) and created_raw:
                c_dt = parse_iso8601(created_raw, f"job {name!r} created_at")
                if min_created is None or c_dt < min_created:
                    min_created = c_dt
            else:
                c_dt = None
            if isinstance(started_raw, str) and started_raw:
                s_dt = parse_iso8601(started_raw, f"job {name!r} started_at")
            else:
                s_dt = None
            if isinstance(completed_raw, str) and completed_raw:
                e_dt = parse_iso8601(completed_raw, f"job {name!r} completed_at")
                if max_completed is None or e_dt > max_completed:
                    max_completed = e_dt
            else:
                e_dt = None
            if c_dt is not None and s_dt is not None:
                job_queue_s += max(0, int((s_dt - c_dt).total_seconds()))
            if s_dt is not None and e_dt is not None:
                run_s = max(0, int((e_dt - s_dt).total_seconds()))
                bucket = classify_job(name)
                if bucket is None:
                    unclassified_jobs.append(name)
                else:
                    buckets[bucket] += run_s

    # Aggregate per-unit evidence records (and their separated build/test/deploy/verify timings).
    units_out: list[dict[str, Any]] = []
    unit_build_s = 0
    unit_test_s = 0
    unit_deploy_s = 0
    unit_verify_s = 0
    if args.unit_results_dir.strip():
        rdir = Path(args.unit_results_dir)
        if not rdir.is_dir():
            _fail_usage(
                f"--unit-results-dir is not a directory: {args.unit_results_dir!r}"
            )
        for f in sorted(rdir.glob("*.json")):
            try:
                rec = json.loads(f.read_text(encoding="utf-8"))
            except (OSError, json.JSONDecodeError) as exc:
                _fail_usage(f"failed to parse unit result {f}: {exc}")
            if not isinstance(rec, dict):
                continue
            timings = rec.get("timings") if isinstance(rec.get("timings"), dict) else {}
            u_build = int(timings.get("build_s", 0) or 0)
            u_test = int(timings.get("test_s", 0) or 0)
            u_deploy = int(timings.get("deploy_s", 0) or 0)
            u_verify = int(timings.get("verify_s", 0) or 0)
            unit_build_s += max(0, u_build)
            unit_test_s += max(0, u_test)
            unit_deploy_s += max(0, u_deploy)
            unit_verify_s += max(0, u_verify)
            checks = rec.get("checks") if isinstance(rec.get("checks"), list) else []
            dest = (
                rec.get("destination")
                if isinstance(rec.get("destination"), dict)
                else {}
            )
            units_out.append(
                {
                    "unit": rec.get("unit", f.stem),
                    "sha": rec.get("sha", ""),
                    "artifact_digest": rec.get("artifact_digest", ""),
                    "checks_total": len(checks),
                    "checks_passed": sum(
                        1
                        for c in checks
                        if isinstance(c, dict) and c.get("conclusion") == "success"
                    ),
                    "outcome": rec.get("outcome", "unknown"),
                    "noop": bool(rec.get("noop", False)),
                    "tag": rec.get("tag", ""),
                    "destination": dest,
                    "live_verify": rec.get("live_verify"),
                    "refusal_reason": rec.get("refusal_reason", ""),
                    "timings": {
                        "build_s": max(0, u_build),
                        "test_s": max(0, u_test),
                        "deploy_s": max(0, u_deploy),
                        "verify_s": max(0, u_verify),
                    },
                }
            )

    # Prefer explicit per-unit step timings when jobs JSON didn't split build/test/verify.
    total_build_s = unit_build_s if unit_build_s > 0 else buckets["build"]
    total_test_s = unit_test_s if unit_test_s > 0 else buckets["test"]
    total_deploy_s = unit_deploy_s if unit_deploy_s > 0 else buckets["deploy"]
    total_verify_s = unit_verify_s if unit_verify_s > 0 else buckets["verify"]
    batch_wait_s = queue_delay_s
    sla_met = (batch_wait_s <= sla_seconds) if batch_wait_s is not None else None

    if min_created is not None and max_completed is not None:
        wall_s = max(0, int((max_completed - min_created).total_seconds()))
    elif event_dt is not None:
        wall_s = max(0, int((now_dt - event_dt).total_seconds()))
    else:
        wall_s = (
            buckets["gate"]
            + buckets["plan"]
            + total_build_s
            + total_test_s
            + total_deploy_s
            + total_verify_s
            + buckets["record"]
        )

    report: dict[str, Any] = {
        "schema": "fleet-delivery-timings/v1",
        "run_id": run_id,
        "run_attempt": run_attempt,
        "batch_id": batch_id,
        "batch_sha": batch_sha,
        "generated_at": format_iso8601(now_dt),
        "fleet": {
            "version": bootstrap_data.get("version", "")
            if isinstance(bootstrap_data, dict)
            else "",
            "sha256": bootstrap_data.get("sha256", "")
            if isinstance(bootstrap_data, dict)
            else "",
            "mode": bootstrap_data.get("mode", "")
            if isinstance(bootstrap_data, dict)
            else "",
        },
        "timings": {
            "batch_wait_s": batch_wait_s,
            "queue_delay_s": queue_delay_s,
            "runner_queue_s": job_queue_s,
            "gate_s": buckets["gate"],
            "plan_s": buckets["plan"],
            "build_s": total_build_s,
            "test_s": total_test_s,
            "deploy_s": total_deploy_s,
            "verify_s": total_verify_s,
            "record_s": buckets["record"],
            "wall_s": wall_s,
            "sla_seconds": sla_seconds,
            "sla_15min_met": sla_met,
        },
        "unclassified_jobs": sorted(unclassified_jobs),
        "plan_summary": plan_data.get("summary", {})
        if isinstance(plan_data, dict)
        else {},
        "units": sorted(units_out, key=lambda u: str(u.get("unit", ""))),
    }

    out_p = Path(args.out_json)
    out_p.parent.mkdir(parents=True, exist_ok=True)
    out_p.write_text(
        json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )

    if args.out_manifest:
        man_p = Path(args.out_manifest)
        man_p.parent.mkdir(parents=True, exist_ok=True)
        manifest = {
            "schema": "fleet-delivery-run-manifest/v1",
            "run_id": run_id,
            "run_attempt": run_attempt,
            "batch_id": batch_id,
            "batch_sha": batch_sha,
            "jobs": manifest_jobs,
        }
        man_p.write_text(
            json.dumps(manifest, indent=2, sort_keys=True) + "\n", encoding="utf-8"
        )

    if args.step_summary:
        sum_p = Path(args.step_summary)
        sum_p.parent.mkdir(parents=True, exist_ok=True)
        sla_text = "n/a" if sla_met is None else ("true" if sla_met else "false")
        lines = [
            "### fleet-delivery timing & evidence summary",
            "",
            "| Metric | Value |",
            "| --- | --- |",
            f"| Batch ID / SHA | `{batch_id}` / `{batch_sha}` |",
            f"| Run / Attempt | `{run_id}` / `{run_attempt}` |",
            f"| Fleet bootstrap | `{report['fleet']['version'] or 'n/a'}` (`{report['fleet']['mode'] or 'n/a'}`) `{report['fleet']['sha256'][:16] if report['fleet']['sha256'] else ''}` |",
            f"| Queue delay (event → gate start) | `{queue_delay_s if queue_delay_s is not None else 'n/a'}s` (SLA ≤ `{sla_seconds}s`: `{sla_text}`) |",
            f"| Runner queue wait | `{job_queue_s}s` |",
            f"| Build time | `{total_build_s}s` |",
            f"| Test time | `{total_test_s}s` |",
            f"| Deploy (promote) time | `{total_deploy_s}s` |",
            f"| Verify time | `{total_verify_s}s` |",
            f"| Wall time | `{wall_s}s` |",
            "",
        ]
        if unclassified_jobs:
            lines.append(
                f"**Unclassified jobs:** {', '.join(f'`{j}`' for j in sorted(unclassified_jobs))}"
            )
            lines.append("")
        if units_out:
            lines.extend(
                [
                    "| Unit | SHA | Artifact Digest | Checks | Outcome | Destination | Build/Test/Deploy/Verify |",
                    "| --- | --- | --- | --- | --- | --- | --- |",
                ]
            )
            for u in sorted(units_out, key=lambda item: str(item.get("unit", ""))):
                t = u["timings"]
                dest = u["destination"]
                dest_str = f"{dest.get('class', '')}:{dest.get('env', dest.get('environment', dest.get('channel', '')))}"
                digest_short = str(u["artifact_digest"])[:23]
                lines.append(
                    f"| `{u['unit']}` | `{str(u['sha'])[:12]}` | `{digest_short}` "
                    f"| `{u['checks_passed']}/{u['checks_total']}` | `{u['outcome']}` "
                    f"| `{dest_str}` | `{t['build_s']}s/{t['test_s']}s/{t['deploy_s']}s/{t['verify_s']}s` |"
                )
            lines.append("")
        with sum_p.open("a", encoding="utf-8") as fh:
            fh.write("\n".join(lines) + "\n")

    print(json.dumps(report, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
