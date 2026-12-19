#!/usr/bin/env python3
"""delivery-gate.py — Coalescing, timing, and production-guard gate for fleet-delivery.yml.

Command-line contract (#3352):
  Every option is explicitly declared and parsed with allow_abbrev=False before
  any subprocess, git, network, or file write operation. Unknown flags, stray
  positionals, duplicate flags, empty required values, and invalid enums exit 2.

Exit codes:
  0  gate evaluation succeeded (check outputs: should_run=true|false)
  2  usage / argument / unreadable input error
  3  refused by guard (for example, production promote from a non-main ref)

Missed-event and queued-work recovery:
  - If a push event is dropped or delayed, the scheduled fallback invokes this
    same gate against origin/main. Because planning compares each unit against
    its own last-released inputs (not the previous commit), any missed commit
    is picked up automatically on the next deployable push or fallback tick.
  - When no deployable work is pending (docs-only, bot record commit, already
    processed SHA, or superseded by a newer main SHA), should_run=false so no
    build runner is allocated.
"""

from __future__ import annotations

import argparse
import datetime as dt
import fnmatch
import json
import os
import re
import subprocess
import sys
from pathlib import Path
from typing import Any

HEX40_RE = re.compile(r"^[0-9a-f]{40}$")
ALLOWED_EVENTS = ("push", "schedule", "workflow_dispatch", "workflow_call")
ALLOWED_MODES = ("plan-only", "promote")
ALLOWED_ENVS = ("production", "staging", "prerelease")
ALLOWED_FLEET_SOURCES = (
    "latest-verified",
    "pinned",
    "current-ref-artifact",
    "build-ref-remotely",
)

DEFAULT_NON_DEPLOYABLE_PATTERNS = [
    "doc/**",
    "planning/**",
    ".agents/**",
    "README.md",
    "AGENTS.md",
]

BOT_ACTORS = frozenset(
    {
        "github-actions[bot]",
        "developing-today-fleet[bot]",
        "dependabot[bot]",
    }
)

RECORD_COMMIT_RE = re.compile(
    r"^(?:cf-worker release: record |fleet-delivery: record )|\[skip delivery\]",
    re.IGNORECASE,
)


def _fail_usage(msg: str) -> None:
    print(f"delivery-gate: usage error: {msg}", file=sys.stderr)
    sys.exit(2)


class _StrictArgumentParser(argparse.ArgumentParser):
    def error(self, message: str) -> None:  # type: ignore[override]
        _fail_usage(message)


class _SingleValueAction(argparse.Action):
    """Reject duplicate occurrences of a value option."""

    def __call__(self, parser, namespace, values, option_string=None):  # type: ignore[override]
        seen = getattr(namespace, "_seen_opts", set())
        if option_string in seen:
            _fail_usage(f"duplicate option: {option_string}")
        seen.add(option_string)
        setattr(namespace, "_seen_opts", seen)
        setattr(namespace, self.dest, values)


def parse_iso8601(raw: str, label: str) -> dt.datetime:
    value = raw.strip()
    if not value:
        _fail_usage(f"{label} must not be empty")
    if value.endswith("Z"):
        value = value[:-1] + "+00:00"
    try:
        parsed = dt.datetime.fromisoformat(value)
    except ValueError as exc:
        _fail_usage(f"{label} is not a valid ISO-8601 timestamp ({raw!r}): {exc}")
    if parsed.tzinfo is None:
        parsed = parsed.replace(tzinfo=dt.timezone.utc)
    return parsed.astimezone(dt.timezone.utc)


def format_iso8601(ts: dt.datetime) -> str:
    return ts.astimezone(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def match_pattern(path: str, pattern: str) -> bool:
    norm = path.lstrip("./")
    if pattern.endswith("/**"):
        prefix = pattern[:-3]
        return norm == prefix or norm.startswith(prefix + "/")
    return fnmatch.fnmatchcase(norm, pattern)


def is_non_deployable(path: str, patterns: list[str]) -> bool:
    return any(match_pattern(path, pat) for pat in patterns)


def run_git(repo_dir: str, args: list[str]) -> str:
    try:
        proc = subprocess.run(
            ["git", "-C", repo_dir, *args],
            check=False,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
    except OSError as exc:
        _fail_usage(f"failed to invoke git: {exc}")
    if proc.returncode != 0:
        raise RuntimeError(
            f"git {' '.join(args)} failed (rc={proc.returncode}): {proc.stderr.strip()}"
        )
    return proc.stdout.strip()


def validate_sha(value: str, label: str) -> str:
    sha = value.strip().lower()
    if not HEX40_RE.match(sha):
        _fail_usage(f"{label} must be a 40-hex commit SHA (got {value!r})")
    return sha


def sanitize_output_value(value: str) -> str:
    # Prevent newline injection into GITHUB_OUTPUT.
    return value.replace("\r", " ").replace("\n", " ")


def build_parser() -> _StrictArgumentParser:
    parser = _StrictArgumentParser(
        prog="delivery-gate.py",
        allow_abbrev=False,
        description=(
            "Resolve batch SHA, coalesce deployable main changes, enforce the "
            "production main-only guard, and report queue delay separately."
        ),
    )
    parser.add_argument(
        "--event-name",
        required=True,
        choices=ALLOWED_EVENTS,
        action=_SingleValueAction,
    )
    parser.add_argument(
        "--source-ref",
        default="main",
        action=_SingleValueAction,
    )
    parser.add_argument(
        "--repo-dir",
        default=".",
        action=_SingleValueAction,
    )
    parser.add_argument(
        "--requested-mode",
        default="",
        action=_SingleValueAction,
    )
    parser.add_argument(
        "--environment",
        default="",
        action=_SingleValueAction,
    )
    parser.add_argument(
        "--channel",
        default="",
        action=_SingleValueAction,
    )
    parser.add_argument(
        "--units",
        default="",
        action=_SingleValueAction,
    )
    parser.add_argument(
        "--fleet-source",
        default="latest-verified",
        choices=ALLOWED_FLEET_SOURCES,
        action=_SingleValueAction,
    )
    parser.add_argument(
        "--fleet-ref",
        default="",
        action=_SingleValueAction,
    )
    parser.add_argument(
        "--batch-window-minutes",
        default="15",
        action=_SingleValueAction,
    )
    parser.add_argument(
        "--event-timestamp",
        default="",
        action=_SingleValueAction,
    )
    parser.add_argument(
        "--now",
        default="",
        action=_SingleValueAction,
    )
    parser.add_argument(
        "--processed-sha",
        default="",
        action=_SingleValueAction,
    )
    parser.add_argument(
        "--actor",
        default="",
        action=_SingleValueAction,
    )
    parser.add_argument(
        "--commit-message",
        default="",
        action=_SingleValueAction,
    )
    parser.add_argument(
        "--changed-files-file",
        default="",
        action=_SingleValueAction,
    )
    parser.add_argument(
        "--main-head-sha",
        default="",
        action=_SingleValueAction,
    )
    parser.add_argument(
        "--resolved-sha",
        default="",
        action=_SingleValueAction,
    )
    parser.add_argument(
        "--non-deployable-patterns",
        default="",
        action=_SingleValueAction,
    )
    parser.add_argument(
        "--format",
        default="json",
        choices=("json", "github-output"),
        action=_SingleValueAction,
    )
    parser.add_argument(
        "--output-json",
        default="",
        action=_SingleValueAction,
    )
    parser.add_argument(
        "--github-output",
        default="",
        action=_SingleValueAction,
    )
    parser.add_argument(
        "--step-summary",
        default="",
        action=_SingleValueAction,
    )
    return parser


def resolve_environment(raw_env: str, raw_channel: str) -> str:
    env = raw_env.strip()
    chan = raw_channel.strip()
    if env and chan and env != chan:
        _fail_usage(
            f"--environment ({env!r}) and --channel ({chan!r}) conflict; specify one or matching values"
        )
    chosen = env or chan or "production"
    if chosen not in ALLOWED_ENVS:
        _fail_usage(
            f"environment/channel must be one of {', '.join(ALLOWED_ENVS)} (got {chosen!r})"
        )
    return chosen


def resolve_mode(event_name: str, requested_mode: str, source_ref: str) -> str:
    req = requested_mode.strip()
    if req:
        if req not in ALLOWED_MODES:
            _fail_usage(
                f"--requested-mode must be one of {', '.join(ALLOWED_MODES)} (got {req!r})"
            )
        return req
    if event_name in ("push", "schedule") and source_ref in ("main", "refs/heads/main"):
        return "promote"
    return "plan-only"


def load_non_deployable_patterns(path: str) -> list[str]:
    if not path:
        return list(DEFAULT_NON_DEPLOYABLE_PATTERNS)
    p = Path(path)
    if not p.is_file():
        _fail_usage(f"--non-deployable-patterns is not a readable file: {path!r}")
    try:
        data = json.loads(p.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        _fail_usage(f"failed to parse --non-deployable-patterns ({path!r}): {exc}")
    if not isinstance(data, list) or not all(
        isinstance(x, str) and x.strip() for x in data
    ):
        _fail_usage(
            "--non-deployable-patterns must be a JSON array of non-empty strings"
        )
    return [x.strip() for x in data]


def load_changed_files(
    args: argparse.Namespace, batch_sha: str, processed_sha: str
) -> list[str] | None:
    if args.changed_files_file:
        p = Path(args.changed_files_file)
        if not p.is_file():
            _fail_usage(
                f"--changed-files-file is not a readable file: {args.changed_files_file!r}"
            )
        lines = [
            line.strip()
            for line in p.read_text(encoding="utf-8").splitlines()
            if line.strip()
        ]
        return lines

    if args.event_name in ("workflow_dispatch", "workflow_call"):
        return None

    try:
        if processed_sha:
            out = run_git(
                args.repo_dir,
                ["diff", "--name-only", f"{processed_sha}..{batch_sha}"],
            )
        else:
            out = run_git(
                args.repo_dir,
                [
                    "diff-tree",
                    "--no-commit-id",
                    "--name-only",
                    "-r",
                    "-m",
                    "--first-parent",
                    batch_sha,
                ],
            )
    except RuntimeError:
        return None
    return [line.strip() for line in out.splitlines() if line.strip()]


def parse_units(raw: str) -> str:
    if not raw.strip():
        return ""
    parts = [p.strip() for p in raw.split(",")]
    cleaned = []
    unit_re = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]*$")
    for p in parts:
        if not p or not unit_re.match(p):
            _fail_usage(f"invalid unit id in --units: {p!r}")
        if p not in cleaned:
            cleaned.append(p)
    return ",".join(cleaned)


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)

    source_ref = args.source_ref.strip()
    if not source_ref:
        _fail_usage("--source-ref must not be empty")
    if source_ref.startswith("-"):
        _fail_usage(f"--source-ref must not look like an option: {source_ref!r}")

    if not Path(args.repo_dir).is_dir():
        _fail_usage(f"--repo-dir is not a directory: {args.repo_dir!r}")

    environment = resolve_environment(args.environment, args.channel)
    mode = resolve_mode(args.event_name, args.requested_mode, source_ref)
    units = parse_units(args.units)

    if args.fleet_source == "pinned" and not args.fleet_ref.strip():
        _fail_usage("--fleet-ref is required when --fleet-source is 'pinned'")

    if not re.fullmatch(r"[0-9]{1,4}", args.batch_window_minutes.strip()):
        _fail_usage(
            f"--batch-window-minutes must be an integer between 1 and 1440 (got {args.batch_window_minutes!r})"
        )
    batch_window_minutes = int(args.batch_window_minutes.strip())
    if batch_window_minutes < 1 or batch_window_minutes > 1440:
        _fail_usage(
            f"--batch-window-minutes must be between 1 and 1440 (got {batch_window_minutes})"
        )

    processed_sha = ""
    if args.processed_sha.strip():
        processed_sha = validate_sha(args.processed_sha, "--processed-sha")

    now_dt = (
        parse_iso8601(args.now, "--now")
        if args.now.strip()
        else dt.datetime.now(tz=dt.timezone.utc)
    )
    event_dt = (
        parse_iso8601(args.event_timestamp, "--event-timestamp")
        if args.event_timestamp.strip()
        else now_dt
    )

    non_deployable_patterns = load_non_deployable_patterns(
        args.non_deployable_patterns.strip()
    )

    # Resolve immutable SHAs (only after all argument validation passed).
    if args.main_head_sha.strip():
        main_head_sha = validate_sha(args.main_head_sha, "--main-head-sha")
    else:
        try:
            main_head_sha = validate_sha(
                run_git(args.repo_dir, ["rev-parse", "origin/main"]),
                "origin/main",
            )
        except RuntimeError as exc:
            _fail_usage(f"unable to resolve origin/main: {exc}")

    if args.resolved_sha.strip():
        batch_sha = validate_sha(args.resolved_sha, "--resolved-sha")
    else:
        try:
            batch_sha = validate_sha(
                run_git(args.repo_dir, ["rev-parse", source_ref]),
                f"--source-ref ({source_ref})",
            )
        except RuntimeError as exc:
            _fail_usage(f"unable to resolve --source-ref ({source_ref}): {exc}")

    commit_msg = args.commit_message
    if not commit_msg and args.event_name in ("push", "schedule"):
        try:
            commit_msg = run_git(args.repo_dir, ["log", "-1", "--format=%s", batch_sha])
        except RuntimeError:
            commit_msg = ""

    queue_delay_s = max(0, int((now_dt - event_dt).total_seconds()))
    window_s = batch_window_minutes * 60
    batch_slot = int(event_dt.timestamp()) // window_s
    batch_id = f"{batch_slot}-{batch_sha[:12]}"
    within_batch_window = queue_delay_s <= window_s

    should_run = True
    blocked = False
    skip_reason = ""
    bot_only = False
    superseded_by = ""
    exit_code = 0

    changed_files = load_changed_files(args, batch_sha, processed_sha)
    changed_count = len(changed_files) if changed_files is not None else -1
    deployable_changed: list[str] = []
    if changed_files is not None:
        deployable_changed = [
            f
            for f in changed_files
            if not is_non_deployable(f, non_deployable_patterns)
        ]

    # Production guard: never quietly promote a non-main ref or unverified SHA to production.
    is_main_ref = source_ref in ("main", "refs/heads/main")
    if mode == "promote" and environment == "production":
        if not is_main_ref or batch_sha != main_head_sha:
            should_run = False
            blocked = True
            skip_reason = (
                f"production-ref-guard: refusing to promote source_ref={source_ref} "
                f"(sha={batch_sha}) to production; must match origin/main head ({main_head_sha})"
            )
            exit_code = 3

    # Coalescing and no-op checks (only if not already refused by production guard).
    if not blocked and args.event_name in ("push", "schedule"):
        if processed_sha and batch_sha == processed_sha:
            should_run = False
            skip_reason = "already-processed"
        elif args.event_name == "push" and batch_sha != main_head_sha:
            should_run = False
            skip_reason = "superseded-by-newer-main"
            superseded_by = main_head_sha
        elif (
            changed_files is not None
            and len(changed_files) > 0
            and len(deployable_changed) == 0
        ):
            if args.actor.strip() in BOT_ACTORS or RECORD_COMMIT_RE.search(
                commit_msg or ""
            ):
                should_run = False
                bot_only = True
                skip_reason = "bot-record-commit"
            else:
                should_run = False
                skip_reason = "non-deployable-only"
        elif (
            args.actor.strip() in BOT_ACTORS
            and RECORD_COMMIT_RE.search(commit_msg or "")
            and (changed_files is None or len(deployable_changed) == 0)
        ):
            should_run = False
            bot_only = True
            skip_reason = "bot-record-commit"
        elif changed_files is not None and len(changed_files) == 0:
            should_run = False
            skip_reason = "no-changed-files"

    # Explicit unit request on manual/call overrides empty diff skip (already excluded above).
    result: dict[str, Any] = {
        "schema": "fleet-delivery-gate/v1",
        "event_name": args.event_name,
        "source_ref": source_ref,
        "batch_sha": batch_sha,
        "main_head_sha": main_head_sha,
        "batch_id": batch_id,
        "batch_slot": batch_slot,
        "batch_window_minutes": batch_window_minutes,
        "environment": environment,
        "mode": mode,
        "units": units,
        "fleet_source": args.fleet_source,
        "fleet_ref": args.fleet_ref.strip(),
        "should_run": should_run,
        "blocked": blocked,
        "skip_reason": skip_reason,
        "superseded_by": superseded_by,
        "bot_only": bot_only,
        "event_timestamp": format_iso8601(event_dt),
        "gate_started_at": format_iso8601(now_dt),
        "queue_delay_s": queue_delay_s,
        "batch_wait_s": queue_delay_s,
        "within_batch_window": within_batch_window,
        "changed_count": changed_count,
        "deployable_changed_count": len(deployable_changed)
        if changed_files is not None
        else -1,
        "deployable_sample": deployable_changed[:20],
        "recovery_note": (
            "Missed push events are recovered by the scheduled fallback run and "
            "per-unit last-released input comparisons in `fleet deploy plan`. "
            "Re-dispatch fleet-delivery.yml with source_ref=main to recover immediately."
        ),
    }

    kv_lines = [
        f"should_run={'true' if should_run else 'false'}",
        f"blocked={'true' if blocked else 'false'}",
        f"skip_reason={sanitize_output_value(skip_reason)}",
        f"batch_sha={batch_sha}",
        f"main_head_sha={main_head_sha}",
        f"batch_id={batch_id}",
        f"batch_window_minutes={batch_window_minutes}",
        f"environment={environment}",
        f"mode={mode}",
        f"units={sanitize_output_value(units)}",
        f"fleet_source={args.fleet_source}",
        f"fleet_ref={sanitize_output_value(args.fleet_ref.strip())}",
        f"event_timestamp={format_iso8601(event_dt)}",
        f"gate_started_at={format_iso8601(now_dt)}",
        f"queue_delay_s={queue_delay_s}",
        f"batch_wait_s={queue_delay_s}",
        f"within_batch_window={'true' if within_batch_window else 'false'}",
        f"bot_only={'true' if bot_only else 'false'}",
    ]

    if args.output_json:
        out_p = Path(args.output_json)
        out_p.parent.mkdir(parents=True, exist_ok=True)
        out_p.write_text(
            json.dumps(result, indent=2, sort_keys=True) + "\n", encoding="utf-8"
        )

    if args.github_output:
        gh_p = Path(args.github_output)
        gh_p.parent.mkdir(parents=True, exist_ok=True)
        with gh_p.open("a", encoding="utf-8") as fh:
            for line in kv_lines:
                fh.write(line + "\n")

    if args.step_summary:
        sum_p = Path(args.step_summary)
        sum_p.parent.mkdir(parents=True, exist_ok=True)
        status_word = (
            "BLOCKED" if blocked else ("RUN" if should_run else f"SKIP ({skip_reason})")
        )
        md = (
            "### fleet-delivery gate\n\n"
            "| Field | Value |\n"
            "| --- | --- |\n"
            f"| Decision | `{status_word}` |\n"
            f"| Event | `{args.event_name}` |\n"
            f"| Batch ID | `{batch_id}` |\n"
            f"| Batch SHA | `{batch_sha}` |\n"
            f"| `origin/main` head | `{main_head_sha}` |\n"
            f"| Mode / Environment | `{mode}` / `{environment}` |\n"
            f"| Fleet Source | `{args.fleet_source}` {f'(`{args.fleet_ref.strip()}`)' if args.fleet_ref.strip() else ''} |\n"
            f"| Queue Delay (event → gate start) | `{queue_delay_s}s` (window `{batch_window_minutes}m`, within_window=`{str(within_batch_window).lower()}`) |\n"
            f"| Changed / Deployable files | `{changed_count}` / `{result['deployable_changed_count']}` |\n"
            "\n"
        )
        with sum_p.open("a", encoding="utf-8") as fh:
            fh.write(md)

    if args.format == "github-output":
        print("\n".join(kv_lines))
    else:
        print(json.dumps(result, indent=2, sort_keys=True))

    if blocked:
        print(f"delivery-gate: {skip_reason}", file=sys.stderr)
    return exit_code


if __name__ == "__main__":
    raise SystemExit(main())
