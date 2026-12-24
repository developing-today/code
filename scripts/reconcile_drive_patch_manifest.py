#!/usr/bin/env python3
"""Validate and transition Drive patch-series MANIFEST.json lifecycle fields (r3).

Enforces doc/living/patch-series-exchange.md r3 immutability invariants:
  - Permitted lifecycle transitions: ready -> landed -> superseded, ready -> superseded.
  - Only lifecycle fields (status, merged_prs, landed_at, superseded_by) may change.
  - immutable MUST remain True.
  - All other fields (patches, hashes, commit/tree SHAs, PR metadata, etc.) MUST stay
    exact deep-equal copies of the published manifest.
  - status == "landed" requires a non-empty sorted list of positive integer PR numbers
    in merged_prs; status == "ready" requires merged_prs to be empty.

Argument contract (#3352):
  Every argument is declared and parsed strictly (allow_abbrev=False) before any
  file read or write. Unknown flags, conflicting modes, or invalid values exit 2.

Usage:
  reconcile_drive_patch_manifest.py --check <manifest.json>
  reconcile_drive_patch_manifest.py --mark-landed <manifest.json> --pr <N> [--pr <N2> ...] [--landed-at <ISO>] (--out <file> | --in-place)
  reconcile_drive_patch_manifest.py --mark-superseded <manifest.json> --superseded-by <ref> (--out <file> | --in-place)
  reconcile_drive_patch_manifest.py --verify-transition <before.json> <after.json>
"""

from __future__ import annotations

import argparse
import copy
import json
import sys
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

VALID_STATUSES = frozenset({"ready", "landed", "superseded"})
ALLOWED_TRANSITIONS: dict[str, frozenset[str]] = {
    "ready": frozenset({"landed", "superseded"}),
    "landed": frozenset({"superseded"}),
    "superseded": frozenset(),
}
PERMITTED_LIFECYCLE_FIELDS = frozenset(
    {"status", "merged_prs", "landed_at", "superseded_by"}
)


def _is_valid_pr_list(raw: Any) -> bool:
    if not isinstance(raw, list):
        return False
    for item in raw:
        if isinstance(item, bool) or not isinstance(item, int) or item <= 0:
            return False
    return True


def _is_valid_iso_utc(raw: Any) -> bool:
    if not isinstance(raw, str) or not raw.strip():
        return False
    try:
        dt = datetime.fromisoformat(raw.replace("Z", "+00:00"))
    except ValueError:
        return False
    return dt.tzinfo is not None


def validate_manifest_state(manifest: Any) -> list[str]:
    """Return a list of invariant violations for a single MANIFEST.json object."""
    errors: list[str] = []
    if not isinstance(manifest, dict):
        return ["manifest root must be a JSON object"]

    status = manifest.get("status")
    if not isinstance(status, str) or status not in VALID_STATUSES:
        errors.append(
            f"status must be one of {sorted(VALID_STATUSES)}, got {status!r}"
        )

    if manifest.get("immutable") is not True:
        errors.append(f"immutable must be True, got {manifest.get('immutable')!r}")

    merged_prs = manifest.get("merged_prs", [])
    if not _is_valid_pr_list(merged_prs):
        errors.append(
            f"merged_prs must be a list of positive integers, got {merged_prs!r}"
        )
    else:
        if status == "ready" and len(merged_prs) > 0:
            errors.append("status 'ready' must have empty merged_prs")
        if status == "landed" and len(merged_prs) == 0:
            errors.append("status 'landed' requires non-empty merged_prs")
        if merged_prs != sorted(set(merged_prs)):
            errors.append("merged_prs must be sorted and unique")

    landed_at = manifest.get("landed_at")
    if landed_at is not None and not _is_valid_iso_utc(landed_at):
        errors.append(
            f"landed_at must be a timezone-aware ISO-8601 timestamp, got {landed_at!r}"
        )

    superseded_by = manifest.get("superseded_by")
    if status == "superseded" and (
        not isinstance(superseded_by, str) or not superseded_by.strip()
    ):
        errors.append("status 'superseded' requires non-empty string superseded_by")
    if superseded_by is not None and (
        not isinstance(superseded_by, str) or not superseded_by.strip()
    ):
        errors.append(
            f"superseded_by must be a non-empty string when present, got {superseded_by!r}"
        )

    patches = manifest.get("patches")
    if not isinstance(patches, list):
        errors.append("patches must be a list")
    return errors


def validate_manifest_transition(before: Any, after: Any) -> list[str]:
    """Verify that moving from `before` to `after` obeys r3 lifecycle and immutability rules."""
    errors: list[str] = []
    if not isinstance(before, dict) or not isinstance(after, dict):
        return ["both before and after manifests must be JSON objects"]

    before_errors = validate_manifest_state(before)
    if before_errors:
        errors.extend(f"before: {e}" for e in before_errors)
    after_errors = validate_manifest_state(after)
    if after_errors:
        errors.extend(f"after: {e}" for e in after_errors)
    if before_errors or after_errors:
        return errors

    b_status = before["status"]
    a_status = after["status"]
    if a_status != b_status and a_status not in ALLOWED_TRANSITIONS.get(
        b_status, frozenset()
    ):
        errors.append(f"illegal status transition: {b_status!r} -> {a_status!r}")

    all_keys = set(before.keys()) | set(after.keys())
    for key in sorted(all_keys):
        if key in PERMITTED_LIFECYCLE_FIELDS:
            continue
        in_b = key in before
        in_a = key in after
        if in_b != in_a or before[key] != after[key]:
            errors.append(f"immutable field modified: {key!r}")

    if b_status == "landed" and a_status in ("landed", "superseded"):
        if not set(before.get("merged_prs", [])).issubset(
            set(after.get("merged_prs", []))
        ):
            errors.append("merged_prs cannot drop previously recorded PR numbers")

    if (
        a_status == b_status
        and all(before.get(k) == after.get(k) for k in PERMITTED_LIFECYCLE_FIELDS)
    ):
        return errors

    return errors


def transition_manifest(
    manifest: dict[str, Any],
    *,
    target_status: str,
    merged_prs: list[int] | None = None,
    landed_at: str | None = None,
    superseded_by: str | None = None,
) -> dict[str, Any]:
    """Return a validated copy of `manifest` transitioned to `target_status`."""
    state_errors = validate_manifest_state(manifest)
    if state_errors:
        raise ValueError(f"invalid source manifest: {'; '.join(state_errors)}")
    if target_status not in VALID_STATUSES:
        raise ValueError(f"invalid target_status: {target_status!r}")

    after = copy.deepcopy(manifest)
    after["status"] = target_status

    if target_status == "landed":
        existing = list(manifest.get("merged_prs", []))
        incoming = list(merged_prs or [])
        if not incoming and not existing:
            raise ValueError("target_status 'landed' requires at least one --pr")
        combined = sorted(set(existing) | set(incoming))
        if not _is_valid_pr_list(combined):
            raise ValueError(f"invalid PR numbers: {incoming!r}")
        after["merged_prs"] = combined
        if landed_at is not None:
            if not _is_valid_iso_utc(landed_at):
                raise ValueError(f"invalid --landed-at timestamp: {landed_at!r}")
            after["landed_at"] = landed_at
        elif "landed_at" not in after:
            after["landed_at"] = (
                datetime.now(timezone.utc)
                .isoformat(timespec="seconds")
                .replace("+00:00", "Z")
            )
    elif target_status == "superseded":
        if not isinstance(superseded_by, str) or not superseded_by.strip():
            raise ValueError(
                "target_status 'superseded' requires non-empty --superseded-by"
            )
        after["superseded_by"] = superseded_by.strip()
        if merged_prs:
            combined = sorted(set(manifest.get("merged_prs", [])) | set(merged_prs))
            if not _is_valid_pr_list(combined):
                raise ValueError(f"invalid PR numbers: {merged_prs!r}")
            after["merged_prs"] = combined

    tx_errors = validate_manifest_transition(manifest, after)
    if tx_errors:
        raise ValueError("; ".join(tx_errors))
    return after


def _load_json(path_str: str) -> Any:
    path = Path(path_str)
    if not path.is_file():
        raise FileNotFoundError(f"file not found: {path}")
    return json.loads(path.read_text(encoding="utf-8"))


def _write_json(path: Path, data: dict[str, Any]) -> None:
    tmp = path.with_suffix(path.suffix + ".tmp")
    tmp.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    tmp.replace(path)


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="reconcile_drive_patch_manifest.py",
        description="Validate and transition Drive patch-series MANIFEST.json lifecycle fields (r3).",
        allow_abbrev=False,
    )
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check", metavar="MANIFEST", help="validate a single manifest")
    mode.add_argument(
        "--mark-landed",
        metavar="MANIFEST",
        help="transition a ready/landed manifest to landed with merged PR number(s)",
    )
    mode.add_argument(
        "--mark-superseded",
        metavar="MANIFEST",
        help="transition a ready/landed manifest to superseded",
    )
    mode.add_argument(
        "--verify-transition",
        nargs=2,
        metavar=("BEFORE", "AFTER"),
        help="verify r3 lifecycle & immutability rules between two manifests",
    )

    parser.add_argument(
        "--pr",
        type=int,
        action="append",
        default=[],
        help="merged GitHub PR number (positive integer; repeatable)",
    )
    parser.add_argument(
        "--landed-at",
        default=None,
        help="UTC ISO-8601 landed timestamp (optional; defaults to now UTC)",
    )
    parser.add_argument(
        "--superseded-by",
        default=None,
        help="superseding folder ID, slug, or PR reference",
    )
    dest = parser.add_mutually_exclusive_group()
    dest.add_argument("--out", default=None, help="destination path for updated manifest")
    dest.add_argument(
        "--in-place", action="store_true", help="atomically overwrite input manifest"
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(sys.argv[1:] if argv is None else argv)

    # Strict #3352 flag combination checks before any file I/O.
    if args.check:
        if args.pr or args.landed_at or args.superseded_by or args.out or args.in_place:
            parser.error("--check does not accept transition or output flags")
    elif args.verify_transition:
        if args.pr or args.landed_at or args.superseded_by or args.out or args.in_place:
            parser.error(
                "--verify-transition does not accept transition or output flags"
            )
    elif args.mark_landed:
        if not args.pr:
            parser.error("--mark-landed requires at least one --pr")
        if any(n <= 0 for n in args.pr):
            parser.error("--pr values must be positive integers")
        if args.superseded_by:
            parser.error("--mark-landed does not accept --superseded-by")
        if not (args.out or args.in_place):
            parser.error("--mark-landed requires --out <file> or --in-place")
        if args.landed_at is not None and not _is_valid_iso_utc(args.landed_at):
            parser.error("--landed-at must be a timezone-aware ISO-8601 timestamp")
    elif args.mark_superseded:
        if not args.superseded_by or not args.superseded_by.strip():
            parser.error("--mark-superseded requires non-empty --superseded-by")
        if args.landed_at:
            parser.error("--mark-superseded does not accept --landed-at")
        if any(n <= 0 for n in args.pr):
            parser.error("--pr values must be positive integers")
        if not (args.out or args.in_place):
            parser.error("--mark-superseded requires --out <file> or --in-place")

    try:
        if args.check:
            data = _load_json(args.check)
            errors = validate_manifest_state(data)
            if errors:
                for err in errors:
                    print(f"error: {err}", file=sys.stderr)
                return 1
            print(
                f"ok: {args.check} (status={data['status']}, "
                f"merged_prs={data.get('merged_prs', [])}, patches={len(data['patches'])})"
            )
            return 0

        if args.verify_transition:
            before = _load_json(args.verify_transition[0])
            after = _load_json(args.verify_transition[1])
            errors = validate_manifest_transition(before, after)
            if errors:
                for err in errors:
                    print(f"error: {err}", file=sys.stderr)
                return 1
            print(
                f"ok: {before['status']} -> {after['status']} "
                f"(merged_prs={after.get('merged_prs', [])}, patches={len(after['patches'])})"
            )
            return 0

        src_path = Path(args.mark_landed or args.mark_superseded)
        before = _load_json(str(src_path))
        if args.mark_landed:
            after = transition_manifest(
                before,
                target_status="landed",
                merged_prs=args.pr,
                landed_at=args.landed_at,
            )
        else:
            after = transition_manifest(
                before,
                target_status="superseded",
                merged_prs=args.pr or None,
                superseded_by=args.superseded_by,
            )
        out_path = src_path if args.in_place else Path(args.out)
        _write_json(out_path, after)
        print(
            f"updated: {out_path} ({before['status']} -> {after['status']}, "
            f"merged_prs={after.get('merged_prs', [])})"
        )
        return 0
    except (FileNotFoundError, json.JSONDecodeError, ValueError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
