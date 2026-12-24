#!/usr/bin/env python3
"""Zero-destroy safety guard and sanitizer for OpenTofu JSON plans.

Operator script argument contract (#3352):
  Every CLI flag and option is declared explicitly in argparse with
  ``allow_abbrev=False`` and validated before any file read or write.
  Unknown flags, abbreviated flags, stray positionals, valueless options,
  and empty string option values exit 2 naming the offending argument.

Security invariant:
  This script NEVER prints or writes ``change.before``, ``change.after``,
  ``change.after_unknown``, ``before_sensitive``, ``after_sensitive``,
  ``variables``, ``prior_state``, ``planned_values``, or ``output_changes``
  values. Only non-sensitive resource addresses, types, action names, and
  aggregate counts are emitted.

Exit codes:
  0  Plan is safe (no deletes unless --allow-destroy; empty if --require-empty).
  1  Unreadable or invalid plan JSON (fails closed).
  2  CLI usage / argument error.
  3  Plan contains delete or replace actions and --allow-destroy was not set.
  4  --require-empty was set and plan contains non-no-op resource changes.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any


KNOWN_ACTIONS = frozenset({"no-op", "create", "read", "update", "delete", "forget"})


class PlanError(ValueError):
    """Raised when the OpenTofu JSON plan cannot be validated safely."""


def classify_actions(actions: Any) -> str:
    """Classify a resource_change.change.actions list deterministically."""
    if not isinstance(actions, list) or not actions:
        raise PlanError(
            f"resource change actions must be a non-empty list, got {type(actions).__name__}"
        )
    for act in actions:
        if not isinstance(act, str) or act not in KNOWN_ACTIONS:
            raise PlanError(f"unrecognized OpenTofu action: {act!r}")

    action_set = set(actions)
    if "delete" in action_set and "create" in action_set:
        return "replace"
    if "delete" in action_set:
        return "delete"
    if action_set == {"no-op"}:
        return "no-op"
    if action_set == {"read"}:
        return "read"
    if action_set == {"forget"}:
        return "forget"
    if "create" in action_set and len(action_set - {"no-op"}) == 1:
        return "create"
    if "update" in action_set and len(action_set - {"no-op"}) == 1:
        return "update"
    return "+".join(sorted(action_set))


def analyze_plan(
    plan: Any,
    *,
    allow_destroy: bool = False,
    require_empty: bool = False,
    environment: str | None = None,
) -> tuple[dict[str, Any], int]:
    """Return a sanitized summary dict and exit code (fails closed on bad input)."""
    if not isinstance(plan, dict):
        raise PlanError("plan JSON top level must be an object")

    if "format_version" not in plan:
        raise PlanError("plan JSON is missing required 'format_version' field")

    raw_changes = plan.get("resource_changes")
    if raw_changes is None:
        raw_changes = []
    if not isinstance(raw_changes, list):
        raise PlanError("plan JSON 'resource_changes' must be a list or null")

    counts = {
        "no-op": 0,
        "read": 0,
        "create": 0,
        "update": 0,
        "delete": 0,
        "replace": 0,
        "forget": 0,
        "other": 0,
    }
    changes: list[dict[str, Any]] = []
    destructive: list[dict[str, Any]] = []
    non_noop_count = 0

    for idx, rc in enumerate(raw_changes):
        if not isinstance(rc, dict):
            raise PlanError(f"resource_changes[{idx}] must be an object")
        address = str(rc.get("address", "")).strip()
        if not address:
            raise PlanError(f"resource_changes[{idx}] is missing 'address'")
        change = rc.get("change")
        if not isinstance(change, dict):
            raise PlanError(
                f"resource_changes[{idx}] ({address}) is missing 'change' object"
            )

        raw_actions = change.get("actions")
        classification = classify_actions(raw_actions)
        if classification in counts:
            counts[classification] += 1
        else:
            counts["other"] += 1

        if classification != "no-op":
            non_noop_count += 1
            entry = {
                "address": address,
                "type": str(rc.get("type", "")),
                "mode": str(rc.get("mode", "")),
                "actions": list(raw_actions),
                "classification": classification,
                "importing": bool(change.get("importing")),
            }
            changes.append(entry)
            if "delete" in raw_actions:
                destructive.append(entry)

    changes.sort(key=lambda c: (c["classification"], c["address"]))
    destructive.sort(key=lambda c: c["address"])

    if destructive and not allow_destroy:
        verdict = "blocked-destroy"
        exit_code = 3
    elif require_empty and non_noop_count > 0:
        verdict = "blocked-not-empty"
        exit_code = 4
    elif destructive and allow_destroy:
        verdict = "allowed-destroy"
        exit_code = 0
    elif non_noop_count == 0:
        verdict = "empty"
        exit_code = 0
    else:
        verdict = "safe"
        exit_code = 0

    summary: dict[str, Any] = {
        "schema_version": 1,
        "format_version": str(plan.get("format_version")),
        "environment": environment,
        "allow_destroy": allow_destroy,
        "require_empty": require_empty,
        "verdict": verdict,
        "counts": counts,
        "total_resource_changes": len(raw_changes),
        "non_noop_count": non_noop_count,
        "destructive_count": len(destructive),
        "destructive_addresses": [d["address"] for d in destructive],
        "changes": changes,
    }
    return summary, exit_code


def render_markdown(summary: dict[str, Any]) -> str:
    """Render a sanitized Markdown report safe for GITHUB_STEP_SUMMARY."""
    c = summary["counts"]
    lines = [
        "## OpenTofu Plan Safety Check",
        "",
        f"- **Verdict**: `{summary['verdict']}`",
        f"- **Environment**: `{summary.get('environment') or 'unspecified'}`",
        f"- **Allow destroy**: `{str(summary['allow_destroy']).lower()}`",
        f"- **Require empty**: `{str(summary['require_empty']).lower()}`",
        "",
        "| Create | Update | Replace | Delete | Forget | Read | No-op |",
        "| ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
        f"| {c['create']} | {c['update']} | {c['replace']} | {c['delete']} | {c['forget']} | {c['read']} | {c['no-op']} |",
        "",
    ]
    if summary["changes"]:
        lines.append("| Address | Classification | Actions | Importing |")
        lines.append("| --- | --- | --- | --- |")
        for ch in summary["changes"]:
            actions_str = ", ".join(ch["actions"])
            lines.append(
                f"| `{ch['address']}` | `{ch['classification']}` | `{actions_str}` | `{str(ch['importing']).lower()}` |"
            )
        lines.append("")
    else:
        lines.append("No non-no-op resource changes planned.")
        lines.append("")
    return "\n".join(lines)


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="check-tofu-plan-safe.py",
        description=(
            "Fail-closed zero-destroy guard and non-sensitive summarizer for "
            "`tofu show -json tfplan`."
        ),
        allow_abbrev=False,
    )
    parser.add_argument(
        "--plan-json",
        required=True,
        help="Path to JSON output from `tofu show -json tfplan`.",
    )
    parser.add_argument(
        "--allow-destroy",
        action="store_true",
        help="Permit plans containing delete or replace actions.",
    )
    parser.add_argument(
        "--require-empty",
        action="store_true",
        help="Fail with exit 4 if any non-no-op resource changes exist.",
    )
    parser.add_argument(
        "--environment",
        help="Optional environment name recorded in the summary.",
    )
    parser.add_argument(
        "--summary-out",
        help="Optional path to write sanitized JSON summary.",
    )
    parser.add_argument(
        "--markdown-out",
        help="Optional path to write sanitized Markdown summary.",
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)

    for opt_name in ("plan_json", "environment", "summary_out", "markdown_out"):
        val = getattr(args, opt_name)
        if val is not None and not str(val).strip():
            parser.error(
                f"option --{opt_name.replace('_', '-')} requires a non-empty value"
            )

    plan_path = Path(args.plan_json)
    try:
        if not plan_path.is_file():
            raise PlanError(f"plan JSON file not found: {plan_path}")
        raw_text = plan_path.read_text(encoding="utf-8")
        if not raw_text.strip():
            raise PlanError("plan JSON file is empty")
        plan = json.loads(raw_text)
        summary, exit_code = analyze_plan(
            plan,
            allow_destroy=args.allow_destroy,
            require_empty=args.require_empty,
            environment=args.environment,
        )
    except (OSError, json.JSONDecodeError, PlanError) as exc:
        print(f"check-tofu-plan-safe: ERROR (fail-closed): {exc}", file=sys.stderr)
        return 1

    summary_json = json.dumps(summary, indent=2, sort_keys=True) + "\n"
    if args.summary_out:
        out_path = Path(args.summary_out)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(summary_json, encoding="utf-8")
    else:
        sys.stdout.write(summary_json)

    if args.markdown_out:
        md_path = Path(args.markdown_out)
        md_path.parent.mkdir(parents=True, exist_ok=True)
        md_path.write_text(render_markdown(summary), encoding="utf-8")

    if exit_code == 3:
        addrs = ", ".join(summary["destructive_addresses"])
        print(
            f"check-tofu-plan-safe: BLOCKED — {summary['destructive_count']} destructive "
            f"change(s) without --allow-destroy: {addrs}",
            file=sys.stderr,
        )
    elif exit_code == 4:
        print(
            f"check-tofu-plan-safe: BLOCKED — expected empty plan, found "
            f"{summary['non_noop_count']} non-no-op change(s)",
            file=sys.stderr,
        )
    return exit_code


if __name__ == "__main__":
    raise SystemExit(main())
