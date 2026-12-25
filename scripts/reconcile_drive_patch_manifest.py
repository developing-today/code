#!/usr/bin/env python3
"""Validate and transition Drive patch-series MANIFEST.json lifecycle fields (r3).

Enforces doc/living/patch-series-exchange.md r3 immutability invariants:
  - Permitted lifecycle transitions: ready -> landed -> superseded, ready -> superseded.
  - Only lifecycle fields (status, merged_prs, landed_at, superseded_by) may change.
    With --allow-legacy-repair, legacy_repair_note may also be recorded while
    preserving original malformed field values verbatim.
  - immutable MUST remain True (unless --allow-legacy-repair permits missing/None
    immutable on historical manifests; explicit immutable=False is always rejected).
  - All other fields (patches, hashes, commit/tree SHAs, PR metadata, etc.) MUST stay
    exact deep-equal copies of the published manifest.
  - status == "landed" requires a non-empty sorted list of positive integer PR numbers
    in merged_prs; status == "ready" requires merged_prs to be empty.

Argument contract (#3352):
  Every argument is declared and parsed strictly (allow_abbrev=False) before any
  file read or write. Unknown flags, conflicting modes, or invalid values exit 2.

Usage:
  reconcile_drive_patch_manifest.py --check <manifest.json> [--diagnose-schema]
  reconcile_drive_patch_manifest.py --mark-landed <manifest.json> --pr <N> [--pr <N2> ...] [--landed-at <ISO>] [--allow-legacy-repair] [--diagnose-schema] (--out <file> | --in-place)
  reconcile_drive_patch_manifest.py --mark-superseded <manifest.json> --superseded-by <ref> [--pr <N> ...] [--allow-legacy-repair] [--diagnose-schema] (--out <file> | --in-place)
  reconcile_drive_patch_manifest.py --verify-transition <before.json> <after.json> [--allow-legacy-repair] [--diagnose-schema]
  reconcile_drive_patch_manifest.py --plan-superseded <listing.json> [--plan-format json|markdown] [--out <file>]
"""

from __future__ import annotations

import argparse
import copy
import json
import re
import sys
from collections import defaultdict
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
LEGACY_REPAIR_FIELD = "legacy_repair_note"
EXPECTED_SCHEMA_VERSION = "2.0.0"
EXPECTED_LAYOUT = "exchange-flat-v1"
DRIVE_FOLDER_MIME = "application/vnd.google-apps.folder"
RESERVED_PUBLISHED_FOLDERS = frozenset({"landed", "superseded", "staging"})
VERSIONED_SERIES_RE = re.compile(r"^(?P<stem>.+)-v(?P<version>\d+)$")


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


def diagnose_manifest_schema(manifest: Any) -> list[str]:
    """Return non-fatal r3 schema-drift diagnostics for a MANIFEST.json object.

    Checks schema_version == "2.0.0", immutable is True, base_sha (>=7-char string),
    and layout == "exchange-flat-v1".
    """
    if not isinstance(manifest, dict):
        return ["manifest root is not a JSON object"]
    findings: list[str] = []

    schema_version = manifest.get("schema_version")
    if schema_version != EXPECTED_SCHEMA_VERSION:
        findings.append(
            f"schema_version should be {EXPECTED_SCHEMA_VERSION!r}, got {schema_version!r}"
        )

    immutable = manifest.get("immutable")
    if immutable is not True:
        if "immutable" not in manifest or immutable is None:
            findings.append("immutable missing (expected True)")
        else:
            findings.append(f"immutable should be True, got {immutable!r}")

    base_sha = manifest.get("base_sha")
    if not isinstance(base_sha, str) or len(base_sha.strip()) < 7:
        has_base_commit = (
            isinstance(manifest.get("base_commit"), str)
            and len(manifest["base_commit"].strip()) >= 7
        )
        suffix = "; base_commit is present" if has_base_commit else ""
        if "base_sha" not in manifest or base_sha is None:
            findings.append(f"base_sha missing (expected >=7-char string{suffix})")
        else:
            findings.append(
                f"base_sha should be >=7-char string, got {base_sha!r}{suffix}"
            )

    layout = manifest.get("layout")
    if layout != EXPECTED_LAYOUT:
        if "layout" not in manifest or layout is None:
            findings.append(f"layout missing (expected {EXPECTED_LAYOUT!r})")
        else:
            findings.append(
                f"layout should be {EXPECTED_LAYOUT!r}, got {layout!r}"
            )

    return findings


def validate_manifest_state(
    manifest: Any, *, allow_legacy_repair: bool = False
) -> list[str]:
    """Return a list of invariant violations for a single MANIFEST.json object."""
    errors: list[str] = []
    if not isinstance(manifest, dict):
        return ["manifest root must be a JSON object"]

    status = manifest.get("status")
    if not isinstance(status, str) or status not in VALID_STATUSES:
        errors.append(
            f"status must be one of {sorted(VALID_STATUSES)}, got {status!r}"
        )

    immutable = manifest.get("immutable")
    if immutable is not True and not (allow_legacy_repair and immutable is None):
        errors.append(f"immutable must be True, got {immutable!r}")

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

    legacy_note = manifest.get(LEGACY_REPAIR_FIELD)
    if legacy_note is not None and (
        not isinstance(legacy_note, str) or not legacy_note.strip()
    ):
        errors.append(
            f"{LEGACY_REPAIR_FIELD} must be a non-empty string when present, got {legacy_note!r}"
        )

    patches = manifest.get("patches")
    if not isinstance(patches, list):
        errors.append("patches must be a list")
    return errors


def validate_manifest_transition(
    before: Any, after: Any, *, allow_legacy_repair: bool = False
) -> list[str]:
    """Verify that moving from `before` to `after` obeys r3 lifecycle and immutability rules."""
    errors: list[str] = []
    if not isinstance(before, dict) or not isinstance(after, dict):
        return ["both before and after manifests must be JSON objects"]

    before_errors = validate_manifest_state(
        before, allow_legacy_repair=allow_legacy_repair
    )
    if before_errors:
        errors.extend(f"before: {e}" for e in before_errors)
    after_errors = validate_manifest_state(
        after, allow_legacy_repair=allow_legacy_repair
    )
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

    has_drift = bool(diagnose_manifest_schema(before))
    all_keys = set(before.keys()) | set(after.keys())
    for key in sorted(all_keys):
        if key in PERMITTED_LIFECYCLE_FIELDS:
            continue
        in_b = key in before
        in_a = key in after
        if key == LEGACY_REPAIR_FIELD and allow_legacy_repair:
            if not has_drift:
                if in_b != in_a or before.get(key) != after.get(key):
                    errors.append(
                        f"{LEGACY_REPAIR_FIELD} cannot be modified when source manifest has no schema drift"
                    )
            elif in_b and (not in_a or before[key] != after[key]):
                errors.append(
                    f"immutable field modified: {key!r} (existing {LEGACY_REPAIR_FIELD} must be preserved verbatim)"
                )
            continue
        if in_b != in_a or before[key] != after[key]:
            errors.append(f"immutable field modified: {key!r}")

    if b_status == "landed" and a_status in ("landed", "superseded"):
        if not set(before.get("merged_prs", [])).issubset(
            set(after.get("merged_prs", []))
        ):
            errors.append("merged_prs cannot drop previously recorded PR numbers")

    return errors


def transition_manifest(
    manifest: dict[str, Any],
    *,
    target_status: str,
    merged_prs: list[int] | None = None,
    landed_at: str | None = None,
    superseded_by: str | None = None,
    allow_legacy_repair: bool = False,
) -> dict[str, Any]:
    """Return a validated copy of `manifest` transitioned to `target_status`."""
    state_errors = validate_manifest_state(
        manifest, allow_legacy_repair=allow_legacy_repair
    )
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

    if allow_legacy_repair:
        drift = diagnose_manifest_schema(manifest)
        if drift and LEGACY_REPAIR_FIELD not in manifest:
            after[LEGACY_REPAIR_FIELD] = (
                "legacy-repair: original values preserved; drift=["
                + "; ".join(drift)
                + "]"
            )

    tx_errors = validate_manifest_transition(
        manifest, after, allow_legacy_repair=allow_legacy_repair
    )
    if tx_errors:
        raise ValueError("; ".join(tx_errors))
    return after


def _extract_listing_items(raw: Any) -> list[dict[str, Any]]:
    if isinstance(raw, list):
        items = raw
    elif isinstance(raw, dict):
        if isinstance(raw.get("files"), list):
            items = raw["files"]
        elif isinstance(raw.get("items"), list):
            items = raw["items"]
        else:
            raise TypeError(
                "listing JSON object must contain a 'files' or 'items' list"
            )
    else:
        raise TypeError("listing JSON must be a list or object with 'files'/'items'")

    result: list[dict[str, Any]] = []
    for idx, entry in enumerate(items):
        if not isinstance(entry, dict):
            raise TypeError(f"listing entry[{idx}] must be a JSON object")
        result.append(entry)
    return result


def plan_superseded_folders(raw_listing: Any) -> dict[str, Any]:
    """Deterministically group `-vN` folders from a Drive `published/` listing JSON.

    Zero network or Drive API calls. Duplicate max-version folders are flagged as
    `ambiguous_latest` and are never emitted as unambiguous `superseded` candidates.
    """
    items = _extract_listing_items(raw_listing)
    groups: dict[str, list[tuple[int, dict[str, Any]]]] = defaultdict(list)
    non_folder_count = 0
    reserved_count = 0
    non_versioned_folder_count = 0
    versioned_folder_count = 0
    skipped_invalid_entries = 0

    for entry in items:
        mime = entry.get("mimeType")
        if mime is not None and mime != DRIVE_FOLDER_MIME:
            non_folder_count += 1
            continue
        name = entry.get("name")
        if not isinstance(name, str) or not name.strip():
            skipped_invalid_entries += 1
            continue
        if name in RESERVED_PUBLISHED_FOLDERS:
            reserved_count += 1
            continue
        match = VERSIONED_SERIES_RE.match(name)
        if not match:
            non_versioned_folder_count += 1
            continue
        versioned_folder_count += 1
        version = int(match.group("version"))
        groups[match.group("stem")].append((version, entry))

    candidates: list[dict[str, Any]] = []
    ambiguous_stems: list[dict[str, Any]] = []
    stem_summaries: list[dict[str, Any]] = []
    older_folders_total = 0
    strictly_older_folders = 0
    duplicate_older_version_stems = 0

    for stem in sorted(groups.keys()):
        entries = sorted(
            groups[stem],
            key=lambda pair: (
                pair[0],
                str(pair[1].get("modifiedTime") or ""),
                str(pair[1].get("id") or ""),
                str(pair[1].get("name") or ""),
            ),
        )
        if len(entries) <= 1:
            continue

        versions = [v for v, _ in entries]
        max_version = versions[-1]
        max_entries = [(v, e) for v, e in entries if v == max_version]
        older_entries = [(v, e) for v, e in entries if v < max_version]
        has_dup_versions = len(versions) != len(set(versions))
        ambiguous_latest = len(max_entries) > 1

        older_folders_total += len(entries) - 1
        strictly_older_folders += len(older_entries)

        if ambiguous_latest:
            latest_ref_name: str | None = None
            latest_ref_id: str | None = None
            ambiguous_stems.append(
                {
                    "stem": stem,
                    "max_version": max_version,
                    "max_version_folders": [
                        {
                            "id": e.get("id"),
                            "name": e.get("name"),
                            "modified_time": e.get("modifiedTime"),
                        }
                        for _, e in max_entries
                    ],
                    "older_folder_count": len(older_entries),
                }
            )
        else:
            _, latest_entry = max_entries[0]
            latest_ref_name = latest_entry.get("name")
            latest_ref_id = latest_entry.get("id")
            if has_dup_versions:
                duplicate_older_version_stems += 1

        for ver, entry in older_entries:
            candidates.append(
                {
                    "stem": stem,
                    "folder_id": entry.get("id"),
                    "folder_name": entry.get("name"),
                    "version": ver,
                    "modified_time": entry.get("modifiedTime"),
                    "superseded_by": latest_ref_name,
                    "superseded_by_id": latest_ref_id,
                    "latest_version": max_version,
                    "ambiguous_latest": ambiguous_latest,
                }
            )

        stem_summaries.append(
            {
                "stem": stem,
                "folder_count": len(entries),
                "latest_version": max_version,
                "latest_folder_name": latest_ref_name,
                "latest_folder_id": latest_ref_id,
                "older_folder_count": len(older_entries),
                "duplicate_versions": has_dup_versions,
                "ambiguous_latest": ambiguous_latest,
            }
        )

    return {
        "schema_version": "1.0.0",
        "mode": "read-only-plan",
        "summary": {
            "total_listing_entries": len(items),
            "non_folder_entries": non_folder_count,
            "reserved_folders": reserved_count,
            "non_versioned_folders": non_versioned_folder_count,
            "versioned_folders": versioned_folder_count,
            "skipped_invalid_entries": skipped_invalid_entries,
            "unique_stems": len(groups),
            "shadowed_stems_total": len(stem_summaries),
            "older_folders_total": older_folders_total,
            "unambiguous_stems": len(stem_summaries) - len(ambiguous_stems),
            "ambiguous_max_version_stems": len(ambiguous_stems),
            "duplicate_older_version_stems": duplicate_older_version_stems,
            "strictly_older_folders": strictly_older_folders,
        },
        "ambiguous_stems": ambiguous_stems,
        "stems": stem_summaries,
        "candidates": candidates,
    }


def format_superseded_plan_markdown(plan: dict[str, Any], *, sample_limit: int = 25) -> str:
    """Render a deterministic Markdown summary of a `plan_superseded_folders` result."""
    s = plan["summary"]
    lines = [
        "# Drive `published/` Shadowed-Version Audit Plan (Read-Only)",
        "",
        "Generated without Drive mutations or API calls.",
        "",
        "## Summary",
        "",
        "| Metric | Count |",
        "|---|---:|",
        f"| Total listing entries | {s['total_listing_entries']} |",
        f"| Non-folder entries | {s['non_folder_entries']} |",
        f"| Reserved folders (`landed`/`superseded`/`staging`) | {s['reserved_folders']} |",
        f"| Non-versioned folders | {s['non_versioned_folders']} |",
        f"| Versioned `-vN` folders | {s['versioned_folders']} |",
        f"| Skipped invalid entries (missing/non-string/blank name) | {s['skipped_invalid_entries']} |",
        f"| Unique `-vN` stems | {s['unique_stems']} |",
        f"| Shadowed stems (`>1` folder) | {s['shadowed_stems_total']} |",
        f"| Older shadowed folders (`total - latest`) | {s['older_folders_total']} |",
        f"| Unambiguous max-version stems | {s['unambiguous_stems']} |",
        f"| Ambiguous duplicate max-version stems | {s['ambiguous_max_version_stems']} |",
        f"| Duplicate older-version stems (unique max) | {s['duplicate_older_version_stems']} |",
        f"| Strictly older candidate folders (`version < max`) | {s['strictly_older_folders']} |",
        "",
    ]

    if plan["ambiguous_stems"]:
        lines.append("## Ambiguous Max-Version Stems (Manual Review Required)")
        lines.append("")
        for item in plan["ambiguous_stems"]:
            names = ", ".join(
                f"`{f['name']}` (`{f['id']}`)" for f in item["max_version_folders"]
            )
            lines.append(
                f"- `{item['stem']}` (max `v{item['max_version']}`): {names}"
            )
        lines.append("")

    sample = plan["candidates"][:sample_limit]
    lines.append(f"## Sample Candidates ({len(sample)} of {len(plan['candidates'])})")
    lines.append("")
    lines.append("| Folder | ID | Version | Superseded By | Ambiguous Latest |")
    lines.append("|---|---|---:|---|---|")
    for c in sample:
        sup = f"`{c['superseded_by']}`" if c["superseded_by"] else "_ambiguous_"
        lines.append(
            f"| `{c['folder_name']}` | `{c['folder_id']}` | `v{c['version']}` | {sup} | `{c['ambiguous_latest']}` |"
        )
    lines.append("")
    return "\n".join(lines)


def _load_json(path_str: str) -> Any:
    path = Path(path_str)
    if not path.is_file():
        raise FileNotFoundError(f"file not found: {path}")
    return json.loads(path.read_text(encoding="utf-8"))


def _write_text(path: Path, content: str) -> None:
    tmp = path.with_suffix(path.suffix + ".tmp")
    tmp.write_text(content, encoding="utf-8")
    tmp.replace(path)


def _write_json(path: Path, data: dict[str, Any]) -> None:
    _write_text(path, json.dumps(data, indent=2, ensure_ascii=False) + "\n")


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
    mode.add_argument(
        "--plan-superseded",
        metavar="LISTING_JSON",
        help="read-only audit plan of shadowed -vN folders from a Drive published/ listing JSON",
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
    parser.add_argument(
        "--diagnose-schema",
        action="store_true",
        help="emit r3 schema-drift diagnostics (schema_version, immutable, base_sha, layout)",
    )
    parser.add_argument(
        "--allow-legacy-repair",
        action="store_true",
        help="permit transitioning historical manifests with missing/None immutable or schema drift while preserving original values and recording legacy_repair_note",
    )
    parser.add_argument(
        "--plan-format",
        choices=("json", "markdown"),
        default=None,
        help="output format for --plan-superseded (default: json)",
    )
    dest = parser.add_mutually_exclusive_group()
    dest.add_argument("--out", default=None, help="destination path for output")
    dest.add_argument(
        "--in-place", action="store_true", help="atomically overwrite input manifest"
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(sys.argv[1:] if argv is None else argv)

    # Strict #3352 flag combination and non-empty value checks before any file I/O.
    if args.check is not None:
        if not args.check.strip():
            parser.error("--check requires a non-empty manifest path")
        if (
            args.pr
            or args.landed_at is not None
            or args.superseded_by is not None
            or args.out is not None
            or args.in_place
            or args.allow_legacy_repair
            or args.plan_format is not None
        ):
            parser.error(
                "--check accepts only --diagnose-schema (no transition, repair, plan, or output flags)"
            )
    elif args.verify_transition is not None:
        if any(not p.strip() for p in args.verify_transition):
            parser.error("--verify-transition requires two non-empty manifest paths")
        if (
            args.pr
            or args.landed_at is not None
            or args.superseded_by is not None
            or args.out is not None
            or args.in_place
            or args.plan_format is not None
        ):
            parser.error(
                "--verify-transition accepts only --allow-legacy-repair and --diagnose-schema"
            )
    elif args.plan_superseded is not None:
        if not args.plan_superseded.strip():
            parser.error("--plan-superseded requires a non-empty listing JSON path")
        if args.out is not None and not args.out.strip():
            parser.error("--out must be a non-empty file path")
        if (
            args.pr
            or args.landed_at is not None
            or args.superseded_by is not None
            or args.in_place
            or args.allow_legacy_repair
            or args.diagnose_schema
        ):
            parser.error(
                "--plan-superseded accepts only --plan-format and --out"
            )
    elif args.mark_landed is not None:
        if not args.mark_landed.strip():
            parser.error("--mark-landed requires a non-empty manifest path")
        if args.plan_format is not None:
            parser.error("--mark-landed does not accept --plan-format")
        if not args.pr:
            parser.error("--mark-landed requires at least one --pr")
        if any(n <= 0 for n in args.pr):
            parser.error("--pr values must be positive integers")
        if args.superseded_by is not None:
            parser.error("--mark-landed does not accept --superseded-by")
        if args.out is not None and not args.out.strip():
            parser.error("--out must be a non-empty file path")
        if not (args.out is not None or args.in_place):
            parser.error("--mark-landed requires --out <file> or --in-place")
        if args.landed_at is not None and not _is_valid_iso_utc(args.landed_at):
            parser.error("--landed-at must be a timezone-aware ISO-8601 timestamp")
    elif args.mark_superseded is not None:
        if not args.mark_superseded.strip():
            parser.error("--mark-superseded requires a non-empty manifest path")
        if args.plan_format is not None:
            parser.error("--mark-superseded does not accept --plan-format")
        if args.superseded_by is None or not args.superseded_by.strip():
            parser.error("--mark-superseded requires non-empty --superseded-by")
        if args.landed_at is not None:
            parser.error("--mark-superseded does not accept --landed-at")
        if any(n <= 0 for n in args.pr):
            parser.error("--pr values must be positive integers")
        if args.out is not None and not args.out.strip():
            parser.error("--out must be a non-empty file path")
        if not (args.out is not None or args.in_place):
            parser.error("--mark-superseded requires --out <file> or --in-place")

    try:
        if args.plan_superseded is not None:
            listing = _load_json(args.plan_superseded)
            plan = plan_superseded_folders(listing)
            fmt = args.plan_format or "json"
            rendered = (
                json.dumps(plan, indent=2, ensure_ascii=False) + "\n"
                if fmt == "json"
                else format_superseded_plan_markdown(plan)
            )
            if args.out is not None:
                _write_text(Path(args.out), rendered)
            else:
                sys.stdout.write(rendered)
            return 0

        if args.check is not None:
            data = _load_json(args.check)
            if args.diagnose_schema:
                for finding in diagnose_manifest_schema(data):
                    print(f"schema-drift: {finding}", file=sys.stderr)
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

        if args.verify_transition is not None:
            before = _load_json(args.verify_transition[0])
            after = _load_json(args.verify_transition[1])
            if args.diagnose_schema:
                for finding in diagnose_manifest_schema(before):
                    print(f"schema-drift (before): {finding}", file=sys.stderr)
                for finding in diagnose_manifest_schema(after):
                    print(f"schema-drift (after): {finding}", file=sys.stderr)
            errors = validate_manifest_transition(
                before, after, allow_legacy_repair=args.allow_legacy_repair
            )
            if errors:
                for err in errors:
                    print(f"error: {err}", file=sys.stderr)
                return 1
            print(
                f"ok: {before['status']} -> {after['status']} "
                f"(merged_prs={after.get('merged_prs', [])}, patches={len(after['patches'])})"
            )
            return 0

        src_path = Path(
            args.mark_landed if args.mark_landed is not None else args.mark_superseded
        )
        before = _load_json(str(src_path))
        if args.diagnose_schema:
            for finding in diagnose_manifest_schema(before):
                print(f"schema-drift: {finding}", file=sys.stderr)
        if args.mark_landed is not None:
            after = transition_manifest(
                before,
                target_status="landed",
                merged_prs=args.pr,
                landed_at=args.landed_at,
                allow_legacy_repair=args.allow_legacy_repair,
            )
        else:
            after = transition_manifest(
                before,
                target_status="superseded",
                merged_prs=args.pr or None,
                superseded_by=args.superseded_by,
                allow_legacy_repair=args.allow_legacy_repair,
            )
        out_path = src_path if args.in_place else Path(args.out)
        _write_json(out_path, after)
        print(
            f"updated: {out_path} ({before['status']} -> {after['status']}, "
            f"merged_prs={after.get('merged_prs', [])})"
        )
        return 0
    except (FileNotFoundError, json.JSONDecodeError, TypeError, ValueError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
