#!/usr/bin/env python3
"""Idempotent P0-P3 GitHub issue dependency graph hygiene CLI (`scripts/graph-hygiene/hygiene.py`).

Operator Script Argument Contract (`doc/agents/operator-script-argument-contract.md`, #3352):
- Declares the complete command-line surface up front via strict `argparse` parsing
  BEFORE any subprocess, network, file write, or mutation occurs.
- Unknown flags, stray positional arguments, conflicting safety modes, or invalid
  `--batch-size` (must be 1..25) / `--cooldown-minutes` (must be >= 0) fail immediately
  with a usage error and exit code 2.
- Default mode is strictly read-only (`--dry-run`); live mutations require explicit `--apply`.
- Exit codes:
  0 = success (read-only audit, dry-run, or live apply with 0 cycles)
  2 = CLI argument / validation error (#3352)
  3 = Tarjan SCC cycle or P1.1 Lab switch inversion abort guard violation
  4 = HTTP 403 / FORBIDDEN / INSUFFICIENT_SCOPES permission block (clean structured report)
  5 = Hard safety-stop violation or unexpected GraphQL/runtime failure
"""

from __future__ import annotations

import argparse
import json
import sys
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

# Ensure co-located `graph_hygiene` package imports cleanly regardless of CWD
_SCRIPT_DIR = Path(__file__).resolve().parent
if str(_SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(_SCRIPT_DIR))

from graph_hygiene.executor import run_plan
from graph_hygiene.graphql_client import (
    GitHubGraphQLClient,
    GraphQLError,
    PermissionBlockedError,
)
from graph_hygiene.manifests import load_class_c_ledger, load_p0_p3_manifests
from graph_hygiene.models import (
    AuditRecord,
    GraphSnapshot,
    PlannedAction,
    parse_iso_utc,
    utc_now_iso,
)
from graph_hygiene.p0_audit import plan_p0_audit
from graph_hygiene.p0_blockers import plan_p0_blockers
from graph_hygiene.p1_edges import plan_p1_edges
from graph_hygiene.p3_hierarchy import plan_p3_hierarchy
from graph_hygiene.safety import (
    DEFAULT_BATCH_SIZE,
    DEFAULT_COOLDOWN_MINUTES,
    MAX_BATCH_SIZE,
    MIN_BATCH_SIZE,
    SafetyStopError,
    validate_batch_size,
    validate_cooldown_minutes,
)
from graph_hygiene.tarjan import CycleViolationError, InversionGuardError, find_cycles


def _parse_only_issues(raw_values: list[str] | None) -> set[int] | None:
    if not raw_values:
        return None
    result: set[int] = set()
    for item in raw_values:
        for part in item.split(","):
            token = part.strip().lstrip("#")
            if not token:
                continue
            try:
                num = int(token)
            except ValueError as exc:
                raise argparse.ArgumentTypeError(
                    f"invalid issue number in --only-issue: {part!r}"
                ) from exc
            if num <= 0:
                raise argparse.ArgumentTypeError(
                    f"issue number in --only-issue must be positive, got {num}"
                )
            result.add(num)
    if not result:
        raise argparse.ArgumentTypeError(
            "--only-issue requires at least one positive issue number"
        )
    return result


def _batch_size_type(raw: str) -> int:
    try:
        val = int(raw)
    except ValueError as exc:
        raise argparse.ArgumentTypeError(
            f"--batch-size must be an integer, got {raw!r}"
        ) from exc
    try:
        return validate_batch_size(val)
    except ValueError as exc:
        raise argparse.ArgumentTypeError(str(exc)) from exc


def _cooldown_type(raw: str) -> int:
    try:
        val = int(raw)
    except ValueError as exc:
        raise argparse.ArgumentTypeError(
            f"--cooldown-minutes must be an integer, got {raw!r}"
        ) from exc
    try:
        return validate_cooldown_minutes(val)
    except ValueError as exc:
        raise argparse.ArgumentTypeError(str(exc)) from exc


def _repo_type(raw: str) -> str:
    if (
        "/" not in raw
        or raw.count("/") != 1
        or any(not p.strip() for p in raw.split("/"))
    ):
        raise argparse.ArgumentTypeError(
            f"--repo must be in 'owner/name' format, got {raw!r}"
        )
    return raw.strip()


def _now_utc_type(raw: str) -> datetime:
    try:
        return parse_iso_utc(raw)
    except ValueError as exc:
        raise argparse.ArgumentTypeError(
            f"--now-utc must be a valid ISO-8601 timestamp, got {raw!r}"
        ) from exc


class _HygieneArgumentParser(argparse.ArgumentParser):
    """Strict root ArgumentParser enforcing cross-subcommand mutual exclusion & list merges."""

    def parse_known_args(
        self,
        args: list[str] | None = None,
        namespace: argparse.Namespace | None = None,
    ) -> tuple[argparse.Namespace, list[str]]:
        ns, extras = super().parse_known_args(args=args, namespace=namespace)
        sub_only = getattr(ns, "_sub_only_issue", None)
        if sub_only:
            merged = list(getattr(ns, "only_issue", None) or [])
            merged.extend(sub_only)
            ns.only_issue = merged
        if hasattr(ns, "_sub_only_issue"):
            delattr(ns, "_sub_only_issue")
        if getattr(ns, "dry_run", False) and getattr(ns, "apply", False):
            self.error("argument --apply: not allowed with argument --dry-run")
        return ns, extras


def _add_common_options(parser: argparse.ArgumentParser, *, is_subparser: bool) -> None:
    suppress = argparse.SUPPRESS if is_subparser else None
    mode_group = parser.add_mutually_exclusive_group()
    mode_group.add_argument(
        "--dry-run",
        action="store_true",
        default=suppress if is_subparser else False,
        help="Plan and verify without mutating GitHub (default mode).",
    )
    mode_group.add_argument(
        "--apply",
        action="store_true",
        default=suppress if is_subparser else False,
        help="Execute eligible GraphQL mutations up to --batch-size.",
    )
    parser.add_argument(
        "--batch-size",
        type=_batch_size_type,
        default=suppress if is_subparser else DEFAULT_BATCH_SIZE,
        help=f"Maximum mutations per run ({MIN_BATCH_SIZE}..{MAX_BATCH_SIZE}, default {DEFAULT_BATCH_SIZE}).",
    )
    parser.add_argument(
        "--cooldown-minutes",
        type=_cooldown_type,
        default=suppress if is_subparser else DEFAULT_COOLDOWN_MINUTES,
        help=f"Skip issues updated within the last N minutes (default {DEFAULT_COOLDOWN_MINUTES}).",
    )
    parser.add_argument(
        "--audit-log",
        type=str,
        default=suppress if is_subparser else None,
        help="Write structured JSON audit log to this path.",
    )
    parser.add_argument(
        "--fixture",
        type=str,
        default=suppress if is_subparser else None,
        help="Offline GraphSnapshot JSON fixture path (no network/gh calls).",
    )
    parser.add_argument(
        "--repo",
        type=_repo_type,
        default=suppress if is_subparser else "developing-today/code",
        help="Target GitHub repository in owner/name format (default developing-today/code).",
    )
    parser.add_argument(
        "--now-utc",
        type=_now_utc_type,
        default=suppress if is_subparser else None,
        help="Override current UTC time (ISO-8601) for deterministic cooldown evaluation.",
    )
    parser.add_argument(
        "--only-issue",
        dest="_sub_only_issue" if is_subparser else "only_issue",
        metavar="ISSUE",
        action="append",
        default=suppress if is_subparser else None,
        help="Restrict planning/execution to specific issue number(s) (repeatable or comma-separated).",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        default=suppress if is_subparser else False,
        help="Emit compact JSON summary to stdout instead of human-readable text.",
    )


def build_parser() -> argparse.ArgumentParser:
    """Build strict #3352-compliant CLI parser."""
    parser = _HygieneArgumentParser(
        prog="hygiene.py",
        description="Idempotent P0-P3 issue dependency graph hygiene toolkit for developing-today/code.",
    )
    _add_common_options(parser, is_subparser=False)

    subparsers = parser.add_subparsers(
        dest="command",
        required=True,
        parser_class=argparse.ArgumentParser,
    )

    # verify-dag
    p_verify = subparsers.add_parser(
        "verify-dag",
        help="Run read-only Tarjan SCC zero-cycle check and live graph hygiene metrics.",
    )
    _add_common_options(p_verify, is_subparser=True)

    # p0-blockers
    p_p0b = subparsers.add_parser(
        "p0-blockers",
        help="Remediate P0.2 (#14866), P0.5 (silently unblocked & D5-c), and P0.6 (in-progress violations).",
    )
    _add_common_options(p_p0b, is_subparser=True)
    p_p0b.add_argument("--only-p0-2", action="store_true", help="Run only P0.2.")
    p_p0b.add_argument("--only-p0-5", action="store_true", help="Run only P0.5.")
    p_p0b.add_argument("--only-p0-6", action="store_true", help="Run only P0.6.")

    # p0-audit
    p_p0a = subparsers.add_parser(
        "p0-audit",
        help="Forensic audit for P0.3 (#9434/#9443/#9491), P0.4 (#8581/#9084), and P0.7 (Xaltha/rulesets).",
    )
    _add_common_options(p_p0a, is_subparser=True)
    p_p0a.add_argument(
        "--repo-dir",
        type=str,
        default=None,
        help="Local git checkout path for read-only P0.3 commit-on-main verification.",
    )
    p_p0a.add_argument(
        "--allow-close",
        action="store_true",
        help="Allow P0.3 close_issue planning ONLY when --repo-dir verifies commit on main.",
    )
    p_p0a.add_argument(
        "--post-decision-comment",
        action="store_true",
        help="Plan P0.4 owner decision options comment on #8581 (still respects --dry-run/--apply).",
    )

    # p1-edges
    p_p1 = subparsers.add_parser(
        "p1-edges",
        help="Remediate P1.1 (#6073 inversion), P1.2 (closed blockers), P1.3 (prose edges), P1.4 (status/blocked).",
    )
    _add_common_options(p_p1, is_subparser=True)
    p_p1.add_argument(
        "--flip-inversion",
        action="store_true",
        help="Include P1.1 Lab switch inversion.",
    )
    p_p1.add_argument(
        "--confirm-inversion-flip",
        action="store_true",
        help="Explicitly confirm owner-approved P1.1 inversion flip on user/escalated #6073-#6075.",
    )
    p_p1.add_argument(
        "--prune-closed",
        action="store_true",
        help="Include P1.2 stale closed blocker pruning.",
    )
    p_p1.add_argument(
        "--wire-prose",
        action="store_true",
        help="Include P1.3 Appendix E.1 + book gates.",
    )
    p_p1.add_argument(
        "--include-inversions",
        action="store_true",
        help="Force P1.3 to attempt wiring #6073 inversion edges (triggers abort guard if inverted edges live).",
    )
    p_p1.add_argument(
        "--label-blocked",
        action="store_true",
        help="Include P1.4 missing status/blocked labels.",
    )

    # p3-hierarchy
    p_p3 = subparsers.add_parser(
        "p3-hierarchy",
        help="Remediate P3.1 (#1184 cap, closed parents, Design Mill) and P3.2 (legacy labels, collisions, queue audit).",
    )
    _add_common_options(p_p3, is_subparser=True)
    p_p3.add_argument(
        "--clean-1184",
        action="store_true",
        help="Include P3.1 #1184 closed sub-issue detachment.",
    )
    p_p3.add_argument(
        "--audit-closed-parents",
        action="store_true",
        help="Include P3.1 Appendix F closed-parent audit.",
    )
    p_p3.add_argument(
        "--unify-design-mill",
        action="store_true",
        help="Include P3.1 Design Mill #10389 unification.",
    )
    p_p3.add_argument(
        "--normalize-labels",
        action="store_true",
        help="Include P3.2 legacy colon label normalization.",
    )
    p_p3.add_argument(
        "--reconcile-collisions",
        action="store_true",
        help="Include P3.2 multi-status reconciliation.",
    )
    p_p3.add_argument(
        "--audit-queue-contradictions",
        action="store_true",
        help="Include P3.2 queue/* vs status/* audit.",
    )
    p_p3.add_argument(
        "--audit-draft-prs",
        action="store_true",
        help="Include P3.2 stale draft PR triage audit.",
    )

    # class-c
    p_cc = subparsers.add_parser(
        "class-c",
        help="Strictly read-only Class [C] safety-stop and external blocker ledger report (F14).",
    )
    _add_common_options(p_cc, is_subparser=True)

    return parser


def _build_class_c_actions(
    snapshot: GraphSnapshot, ledger: dict[str, Any]
) -> tuple[list[PlannedAction], dict[str, Any]]:
    actions: list[PlannedAction] = []
    open_d5_a = 0
    for entry in ledger.get("d5_a_gates") or []:
        num = int(entry["issue"])
        issue = snapshot.get_issue(num)
        is_open = bool(issue is not None and issue.is_open)
        if is_open:
            open_d5_a += 1
        actions.append(
            PlannedAction(
                playbook_id="Class-C",
                action_type="audit_only",
                issue_number=num,
                issue_id=issue.id if issue else "",
                summary=(
                    f"Class [C] D5-a #{num} ({entry.get('category')}): "
                    f"{'OPEN' if is_open else 'CLOSED/NOT_IN_OPEN_SNAPSHOT'} — {entry.get('reason')}"
                ),
                params={
                    "section": "d5_a_gates",
                    "category": entry.get("category"),
                    "state": "OPEN" if is_open else "CLOSED_OR_ABSENT",
                },
                mutates=False,
                phase=60,
            )
        )

    open_homes = 0
    for num in (int(x) for x in (ledger.get("shipped_tracking_homes") or [])):
        issue = snapshot.get_issue(num)
        is_open = bool(issue is not None and issue.is_open)
        if is_open:
            open_homes += 1
        actions.append(
            PlannedAction(
                playbook_id="Class-C",
                action_type="audit_only",
                issue_number=num,
                issue_id=issue.id if issue else "",
                summary=(
                    f"Class [C] Shipped Tracking Home #{num}: "
                    f"{'OPEN' if is_open else 'CLOSED/NOT_IN_OPEN_SNAPSHOT'} — DO NOT auto-close"
                ),
                params={
                    "section": "shipped_tracking_homes",
                    "state": "OPEN" if is_open else "CLOSED_OR_ABSENT",
                },
                mutates=False,
                phase=60,
            )
        )

    for bnd in ledger.get("external_boundaries") or []:
        issue_num = int(bnd.get("issue", 0))
        actions.append(
            PlannedAction(
                playbook_id="Class-C",
                action_type="audit_only",
                issue_number=issue_num,
                issue_id="",
                summary=f"Class [C] External Boundary [{bnd.get('id')}]: {bnd.get('title')} — {bnd.get('reason')}",
                params={"section": "external_boundaries", **bnd},
                mutates=False,
                phase=60,
            )
        )

    for pr in ledger.get("held_do_not_merge_prs") or []:
        pr_num = int(pr["pr"])
        pr_obj = snapshot.pull_requests.get(pr_num)
        actions.append(
            PlannedAction(
                playbook_id="Class-C",
                action_type="audit_only",
                issue_number=pr_num,
                issue_id=str(pr_obj.get("id", "")) if pr_obj else "",
                summary=(
                    f"Class [C] Held/DO-NOT-MERGE PR #{pr_num}: "
                    f"{pr.get('reason')} — DO NOT merge or ready-up"
                ),
                params={
                    "section": "held_do_not_merge_prs",
                    "pr": pr_num,
                    "live_present": pr_obj is not None,
                },
                mutates=False,
                phase=60,
            )
        )

    summary_meta = {
        "d5_a_total": len(ledger.get("d5_a_gates") or []),
        "d5_a_open_in_snapshot": open_d5_a,
        "shipped_tracking_homes_total": len(ledger.get("shipped_tracking_homes") or []),
        "shipped_tracking_homes_open_in_snapshot": open_homes,
        "external_boundaries_total": len(ledger.get("external_boundaries") or []),
        "held_prs_total": len(ledger.get("held_do_not_merge_prs") or []),
    }
    return actions, summary_meta


def _compute_graph_metrics(snapshot: GraphSnapshot) -> dict[str, Any]:
    open_issues = snapshot.open_issues()
    stale_closed_edges = sum(len(i.closed_blockers) for i in open_issues)
    stale_closed_issues = sum(1 for i in open_issues if i.closed_blockers)
    in_progress_blocked = sum(
        1
        for i in open_issues
        if "status/in-progress" in i.label_set and i.open_blockers
    )
    open_blocked_missing_label = sum(
        1
        for i in open_issues
        if i.open_blockers
        and not (i.label_set & {"status/blocked", "status/waiting-dependency"})
    )
    closed_parents = sum(
        1 for i in open_issues if i.parent is not None and i.parent.is_closed
    )
    legacy_colon = sum(len(i.legacy_colon_status_labels) for i in open_issues)
    multi_status = sum(
        1
        for i in open_issues
        if len([l for l in i.status_labels if l != "status/in_progress"]) >= 2
    )
    i1184 = snapshot.get_issue(1184)
    return {
        "open_issues": len(open_issues),
        "open_blocked_by_edges": len(snapshot.open_blocked_by_edges()),
        "stale_closed_blocked_by_edges": stale_closed_edges,
        "stale_closed_blocked_by_issues": stale_closed_issues,
        "in_progress_with_open_blockers": in_progress_blocked,
        "open_blocked_missing_blocked_label": open_blocked_missing_label,
        "open_issues_with_closed_parent": closed_parents,
        "legacy_colon_status_labels": legacy_colon,
        "multi_status_collisions": multi_status,
        "issue_1184_sub_issues_total": i1184.sub_issues_total if i1184 else None,
        "issue_1184_closed_sub_issues": len(i1184.closed_sub_issues) if i1184 else None,
    }


def _format_human_summary(record: AuditRecord) -> str:
    lines = [
        f"=== graph-hygiene [{record.command}] mode={record.mode} repo={record.repo} ===",
        (
            f"Batch cap: {record.batch_size} | Cooldown: {record.cooldown_minutes}m | "
            f"Tarjan SCC cycles: pre={len(record.pre_tarjan_cycles)}, post={len(record.post_tarjan_cycles)}"
        ),
        f"Counts: {json.dumps(record.counts, sort_keys=True)}",
    ]
    if record.metadata:
        lines.append(f"Metadata: {json.dumps(record.metadata, sort_keys=True)}")
    if record.permission_blocked and record.permission_error:
        lines.append(
            f"PERMISSION BLOCKED (HTTP 403 / FORBIDDEN): {record.permission_error.get('message')}"
        )
    for outcome in record.outcomes[:40]:
        act = outcome.action
        lines.append(
            f"  [{outcome.status}] ({act.playbook_id}/{act.action_type}) #{act.issue_number}: "
            f"{act.summary}"
            + (
                f" — {outcome.detail}"
                if outcome.status in {"skipped_safety", "permission_blocked", "failed"}
                else ""
            )
        )
    if len(record.outcomes) > 40:
        lines.append(
            f"  ... ({len(record.outcomes) - 40} more outcome(s); see --audit-log or --json)"
        )
    return "\n".join(lines)


def main(
    argv: list[str] | None = None,
    *,
    client: GitHubGraphQLClient | None = None,
) -> int:
    """CLI entrypoint returning process exit code."""
    parser = build_parser()
    args = parser.parse_args(argv)

    # Explicit cross-subcommand mutual exclusion guard (#3352)
    if args.dry_run and args.apply:
        parser.error("argument --apply: not allowed with argument --dry-run")

    # Validate --only-issue up front BEFORE any I/O (#3352)
    try:
        only_issues = _parse_only_issues(args.only_issue)
    except argparse.ArgumentTypeError as exc:
        parser.error(str(exc))

    # Reject `--apply` paired with `--fixture` unless an injected client was supplied (tests)
    if args.apply and args.fixture and client is None:
        parser.error(
            "--apply cannot be used with offline --fixture mode (use --dry-run)."
        )

    # Reject `--apply` on strictly read-only commands (`verify-dag`, `class-c`)
    if args.apply and args.command in {"verify-dag", "class-c"}:
        parser.error(
            f"subcommand {args.command!r} is strictly read-only and does not accept --apply."
        )

    now_utc = args.now_utc or datetime.now(UTC)
    manifests = load_p0_p3_manifests()
    needs_prs = args.command in {"p0-audit", "p3-hierarchy", "class-c"}

    try:
        if args.fixture:
            snapshot = GraphSnapshot.load_fixture(args.fixture)
            active_client = client
        else:
            active_client = client or GitHubGraphQLClient(repo=args.repo)
            snapshot = active_client.fetch_open_issues(
                include_pull_requests=needs_prs,
                # Ref-label enrichment feeds the per-endpoint safety evaluation of
                # the P1/P3 planners and the executor's co-endpoint re-check; the
                # read-only / P0 commands plan no co-endpoint mutations.
                enrich_ref_labels=args.command in {"p1-edges", "p3-hierarchy"},
            )
    except PermissionBlockedError as exc:
        err_payload = {
            "command": args.command,
            "mode": "apply" if args.apply else "dry-run",
            "permission_blocked": True,
            "permission_error": exc.to_dict(),
        }
        print(json.dumps(err_payload, indent=2), file=sys.stderr)
        return 4
    except (GraphQLError, OSError, ValueError, KeyError, TypeError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 5

    try:
        metadata: dict[str, Any] = {"graph_metrics": _compute_graph_metrics(snapshot)}
        actions: list[PlannedAction] = []

        if args.command == "verify-dag":
            cycles = find_cycles(snapshot.open_blocking_adjacency())
            record = AuditRecord(
                command="verify-dag",
                repo=snapshot.repo,
                mode="read-only",
                started_at_utc=utc_now_iso(now_utc),
                finished_at_utc=utc_now_iso(now_utc),
                batch_size=args.batch_size,
                cooldown_minutes=args.cooldown_minutes,
                pre_tarjan_cycles=cycles,
                post_tarjan_cycles=cycles,
                counts={
                    "cycles_detected": len(cycles),
                    "open_issues": len(snapshot.open_issues()),
                },
                permission_blocked=False,
                permission_error=None,
                outcomes=[],
                metadata=metadata,
            )
            if args.audit_log:
                out_path = Path(args.audit_log)
                out_path.parent.mkdir(parents=True, exist_ok=True)
                out_path.write_text(
                    json.dumps(record.to_dict(), indent=2) + "\n", encoding="utf-8"
                )
            print(
                json.dumps(record.to_dict(), indent=2)
                if args.json
                else _format_human_summary(record)
            )
            return 3 if cycles else 0

        if args.command == "p0-blockers":
            any_sel = args.only_p0_2 or args.only_p0_5 or args.only_p0_6
            actions = plan_p0_blockers(
                snapshot,
                manifests,
                now_utc=now_utc,
                cooldown_minutes=args.cooldown_minutes,
                include_p0_2=args.only_p0_2 if any_sel else True,
                include_p0_5=args.only_p0_5 if any_sel else True,
                include_p0_6=args.only_p0_6 if any_sel else True,
                class_c_ledger=load_class_c_ledger(),
            )
        elif args.command == "p0-audit":
            if (
                args.post_decision_comment
                and not args.fixture
                and active_client is not None
            ):
                parked_num = int((manifests.get("p0_4") or {}).get("parked_root", 8581))
                parked_issue = snapshot.get_issue(parked_num)
                if parked_issue is not None and parked_issue.is_open:
                    fetched_comments = active_client.fetch_comments_for_issues(
                        [parked_num], last=20
                    )
                    parked_issue.comments = fetched_comments.get(parked_num, [])
            actions = plan_p0_audit(
                snapshot,
                manifests,
                now_utc=now_utc,
                cooldown_minutes=args.cooldown_minutes,
                repo_dir=args.repo_dir,
                allow_close=args.allow_close,
                post_decision_comment=args.post_decision_comment,
            )
        elif args.command == "p1-edges":
            any_sel = (
                args.flip_inversion
                or args.prune_closed
                or args.wire_prose
                or args.label_blocked
            )
            actions = plan_p1_edges(
                snapshot,
                manifests,
                now_utc=now_utc,
                cooldown_minutes=args.cooldown_minutes,
                include_p1_1=args.flip_inversion if any_sel else True,
                confirm_inversion_flip=args.confirm_inversion_flip,
                include_p1_2=args.prune_closed if any_sel else True,
                include_p1_3=args.wire_prose if any_sel else True,
                include_inversions=args.include_inversions,
                include_p1_4=args.label_blocked if any_sel else True,
            )
        elif args.command == "p3-hierarchy":
            any_sel = any(
                [
                    args.clean_1184,
                    args.audit_closed_parents,
                    args.unify_design_mill,
                    args.normalize_labels,
                    args.reconcile_collisions,
                    args.audit_queue_contradictions,
                    args.audit_draft_prs,
                ]
            )
            actions = plan_p3_hierarchy(
                snapshot,
                manifests,
                now_utc=now_utc,
                cooldown_minutes=args.cooldown_minutes,
                include_1184=args.clean_1184 if any_sel else True,
                include_closed_parents=args.audit_closed_parents if any_sel else True,
                include_design_mill=args.unify_design_mill if any_sel else True,
                include_legacy_labels=args.normalize_labels if any_sel else True,
                include_multi_status=args.reconcile_collisions if any_sel else True,
                include_queue_contradictions=args.audit_queue_contradictions
                if any_sel
                else True,
                include_draft_prs=args.audit_draft_prs if any_sel else True,
            )
        elif args.command == "class-c":
            ledger = load_class_c_ledger()
            actions, cc_meta = _build_class_c_actions(snapshot, ledger)
            metadata["class_c_summary"] = cc_meta

        record = run_plan(
            command=args.command,
            snapshot=snapshot,
            actions=actions,
            apply=bool(args.apply),
            client=active_client,
            batch_size=args.batch_size,
            cooldown_minutes=args.cooldown_minutes,
            only_issues=only_issues,
            audit_log_path=args.audit_log,
            now_utc=now_utc,
            metadata=metadata,
        )
    except (CycleViolationError, InversionGuardError) as exc:
        print(f"DAG GATE ABORT: {exc}", file=sys.stderr)
        return 3
    except PermissionBlockedError as exc:
        err_payload = {
            "command": args.command,
            "mode": "apply" if args.apply else "dry-run",
            "permission_blocked": True,
            "permission_error": exc.to_dict(),
        }
        print(json.dumps(err_payload, indent=2), file=sys.stderr)
        return 4
    except SafetyStopError as exc:
        print(f"SAFETY STOP ABORT: {exc}", file=sys.stderr)
        return 5
    except (GraphQLError, OSError, ValueError, KeyError, TypeError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 5

    print(
        json.dumps(record.to_dict(), indent=2)
        if args.json
        else _format_human_summary(record)
    )
    if record.permission_blocked:
        return 4
    if record.counts.get("failed", 0) > 0:
        return 5
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
