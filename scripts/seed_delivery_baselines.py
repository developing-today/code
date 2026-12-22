#!/usr/bin/env python3
"""Seed missing `deploy-records/v1` baselines from workers.json and GitHub Releases.

Reads `deploy/units.json` (`deploy-units/v1`), `pm-stack/platform/workers.json`,
an existing `deploy-records/v1` ledger snapshot, and optionally a GitHub
Releases API JSON array, and emits a deterministic, sorted `deploy-records/v1`
document compatible with `fleet-units::model::Records` and
`fleet-release::ledger::DeployRecords`.

Precedence (strictly fail-safe; existing ledger records always win):
  1. Existing ledger entry (`last_released` / `last_attempt` / extra fields)
     ALWAYS wins untouched. Units absent from `--registry` are preserved.
  2. For `kind == "worker"` units missing `last_released`, map
     `workers.json` `lastDeployedCommit` (valid non-zero 40-hex lowercase SHA
     only) with worker name -> unit id normalization matching
     `deploy/units.json` and `deploy/workers-migration-matrix.json`.
  3. When `--releases-json` is provided, for binary/android units missing
     `last_released`, map the newest non-draft GitHub Release (`fleet/v*` or
     `fleet-static-*` -> `fleet` preferring `fleet/v*`,
     `id-launchpad-v*` -> `id-launchpad`,
     `pm-console-android-v*` -> `pm-console-android`, `mcpx/v*` -> `mcpx`)
     using `target_commitish` ONLY if it is a valid non-zero 40-hex lowercase
     SHA.

Argument contract (#3352):
  Every argument is declared below via `argparse.ArgumentParser(allow_abbrev=False)`
  and parsed strictly before any file read or write. Unknown flags, abbreviated
  flags, duplicate single-value flags, empty/whitespace values, missing required
  flags, and stray positionals are usage errors (exit 2). Both `--opt value`
  and `--opt=value` are accepted identically.

Exit codes:
  0  seeded `deploy-records/v1` document written cleanly
  2  usage error or invalid/unreadable input JSON

Refs #25896, #28197.
"""

from __future__ import annotations

import argparse
import copy
import datetime as dt
import json
import os
import re
import sys
import tempfile
from dataclasses import dataclass
from pathlib import Path
from typing import Any

REGISTRY_SCHEMA = "deploy-units/v1"
RECORDS_SCHEMA = "deploy-records/v1"
DEFAULT_AT = "1970-01-01T00:00:00Z"

RE_SHA40 = re.compile(r"^[0-9a-f]{40}$")
RE_DATE_ONLY = re.compile(r"^\d{4}-\d{2}-\d{2}$")

# Inverse of WORKERS_JSON_ALIAS in deploy/test_workers_matrix.py.
WORKER_NAME_ALIASES: dict[str, str] = {
    "atlas-search": "atlas-search-worker",
    "mcpx": "mcpx-worker",
    "id-launchpad": "id-launchpad-worker",
}

# Release tag prefix -> (registry unit id, priority where lower is preferred).
RELEASE_PREFIX_RULES: tuple[tuple[str, str, int], ...] = (
    ("fleet/v", "fleet", 0),
    ("fleet-static-", "fleet", 1),
    ("id-launchpad-v", "id-launchpad", 0),
    ("pm-console-android-v", "pm-console-android", 0),
    ("mcpx/v", "mcpx", 0),
)


class InputError(Exception):
    """Raised on unreadable or schema-invalid input files (exit 2)."""


@dataclass(frozen=True)
class ReleaseCandidate:
    unit_id: str
    priority: int
    sort_ts: float
    tag_name: str
    sha: str
    at: str


def is_valid_sha40(value: Any) -> bool:
    """Return True iff value is a valid, non-zero 40-char lowercase hex SHA."""
    return (
        isinstance(value, str)
        and bool(RE_SHA40.match(value))
        and value != ("0" * 40)
    )


def normalize_checked_timestamp(raw: Any) -> str:
    """Normalize workers.json `checked` value to RFC 3339 UTC timestamp."""
    if not isinstance(raw, str):
        return DEFAULT_AT
    text = raw.strip()
    if not text:
        return DEFAULT_AT
    if RE_DATE_ONLY.match(text):
        return f"{text}T00:00:00Z"
    if parse_iso_timestamp(text) is not None:
        return text
    return DEFAULT_AT


def parse_iso_timestamp(raw: Any) -> float | None:
    """Parse an ISO-8601 / RFC 3339 timestamp string into UTC epoch seconds."""
    if not isinstance(raw, str):
        return None
    text = raw.strip()
    if not text:
        return None
    if text.endswith("Z"):
        text = text[:-1] + "+00:00"
    try:
        parsed = dt.datetime.fromisoformat(text)
    except ValueError:
        return None
    if parsed.tzinfo is None:
        parsed = parsed.replace(tzinfo=dt.timezone.utc)
    return parsed.astimezone(dt.timezone.utc).timestamp()


def _no_duplicate_keys_hook(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    obj: dict[str, Any] = {}
    for key, val in pairs:
        if key in obj:
            raise InputError(f"duplicate JSON object key {key!r}")
        obj[key] = val
    return obj


def load_json_file(
    path: Path, label: str, *, reject_duplicate_keys: bool = False
) -> Any:
    """Read and parse a JSON file, raising InputError on any error."""
    try:
        raw = path.read_text(encoding="utf-8")
    except OSError as exc:
        raise InputError(f"cannot read {label} at {path}: {exc}") from exc
    try:
        if reject_duplicate_keys:
            return json.loads(raw, object_pairs_hook=_no_duplicate_keys_hook)
        return json.loads(raw)
    except InputError as exc:
        raise InputError(f"invalid {label} at {path}: {exc}") from exc
    except json.JSONDecodeError as exc:
        raise InputError(f"invalid JSON in {label} at {path}: {exc}") from exc


def build_worker_index(
    registry: dict[str, Any],
) -> tuple[set[str], set[str], dict[str, list[str]]]:
    """Return (all_unit_ids, worker_unit_ids, cf_worker_live_resource_map)."""
    if not isinstance(registry, dict):
        raise InputError("registry root must be a JSON object")
    if registry.get("schema") != REGISTRY_SCHEMA:
        raise InputError(
            f"unsupported registry schema {registry.get('schema')!r}; "
            f"expected {REGISTRY_SCHEMA!r}"
        )
    raw_units = registry.get("units")
    if not isinstance(raw_units, list):
        raise InputError("registry 'units' must be a list")

    all_unit_ids: set[str] = set()
    worker_unit_ids: set[str] = set()
    live_cf_workers: dict[str, list[str]] = {}
    for entry in raw_units:
        if not isinstance(entry, dict):
            raise InputError("registry 'units' entries must be objects")
        uid = entry.get("id")
        kind = entry.get("kind")
        if not isinstance(uid, str) or not uid:
            raise InputError("registry unit missing non-empty string 'id'")
        if not isinstance(kind, str) or not kind:
            raise InputError(f"registry unit {uid!r} missing non-empty string 'kind'")
        if uid in all_unit_ids:
            raise InputError(f"duplicate registry unit id {uid!r}")
        all_unit_ids.add(uid)
        if kind == "worker":
            worker_unit_ids.add(uid)
            live_resources = entry.get("live_resources")
            if isinstance(live_resources, list):
                for res in live_resources:
                    if (
                        isinstance(res, dict)
                        and res.get("type") == "cf-worker"
                        and isinstance(res.get("id"), str)
                        and res["id"]
                    ):
                        live_cf_workers.setdefault(res["id"], []).append(uid)
    return all_unit_ids, worker_unit_ids, live_cf_workers


def resolve_worker_unit_id(
    worker_name: str,
    worker_unit_ids: set[str],
    live_cf_workers: dict[str, list[str]],
) -> str | None:
    """Map a workers.json worker name to a `kind == 'worker'` registry unit id."""
    alias = WORKER_NAME_ALIASES.get(worker_name)
    if alias is not None and alias in worker_unit_ids:
        return alias

    live_matches = live_cf_workers.get(worker_name, [])
    if len(live_matches) == 1:
        return live_matches[0]

    suffixed = f"{worker_name}-worker"
    if suffixed in worker_unit_ids:
        return suffixed

    if worker_name in worker_unit_ids:
        return worker_name

    return None


def match_release_rule(tag_name: str) -> tuple[str, int] | None:
    """Return (unit_id, priority) for a recognized GitHub Release tag name."""
    for prefix, unit_id, priority in RELEASE_PREFIX_RULES:
        if tag_name.startswith(prefix):
            return unit_id, priority
    return None


def seed_baselines(
    registry: dict[str, Any],
    workers_doc: dict[str, Any],
    ledger_doc: dict[str, Any],
    releases_doc: list[Any] | None = None,
) -> dict[str, Any]:
    """Compute seeded `deploy-records/v1` document deterministically."""
    all_unit_ids, worker_unit_ids, live_cf_workers = build_worker_index(registry)

    if not isinstance(ledger_doc, dict):
        raise InputError("ledger-records root must be a JSON object")
    if ledger_doc.get("schema") != RECORDS_SCHEMA:
        raise InputError(
            f"unsupported ledger-records schema {ledger_doc.get('schema')!r}; "
            f"expected {RECORDS_SCHEMA!r}"
        )
    raw_ledger_units = ledger_doc.get("units")
    if not isinstance(raw_ledger_units, dict):
        raise InputError("ledger-records 'units' must be a JSON object")

    raw_diagnostics = ledger_doc.get("diagnostics", [])
    if not isinstance(raw_diagnostics, list):
        raise InputError("ledger-records 'diagnostics' must be a list")

    ledger_tip = ledger_doc.get("ledger_tip")
    if ledger_tip is not None and not isinstance(ledger_tip, str):
        raise InputError("ledger-records 'ledger_tip' must be a string or null")

    has_generated_at = "generated_at" in ledger_doc
    generated_at = ledger_doc.get("generated_at")
    if has_generated_at and not isinstance(generated_at, str):
        raise InputError("ledger-records 'generated_at' must be a string")

    if not isinstance(workers_doc, dict):
        raise InputError("workers-json root must be a JSON object")
    raw_workers = workers_doc.get("workers")
    if not isinstance(raw_workers, list):
        raise InputError("workers-json 'workers' must be a list")

    if releases_doc is not None and not isinstance(releases_doc, list):
        raise InputError("releases-json root must be a JSON array")

    # 1. Start with a full deep copy of ledger units so existing records and
    #    unknown/unregistered unit entries are always preserved untouched.
    units: dict[str, dict[str, Any]] = {}
    for uid in sorted(raw_ledger_units):
        entry = raw_ledger_units[uid]
        if not isinstance(entry, dict):
            raise InputError(f"ledger-records entry for {uid!r} must be an object")
        units[uid] = copy.deepcopy(entry)

    # 2. Seed missing worker baselines from pm-stack/platform/workers.json.
    workers_at = normalize_checked_timestamp(workers_doc.get("checked"))
    worker_candidates: list[tuple[str, str, str]] = []
    for worker in raw_workers:
        if not isinstance(worker, dict):
            continue
        name = worker.get("name")
        if not isinstance(name, str) or not name:
            continue
        commit = worker.get("lastDeployedCommit")
        if not is_valid_sha40(commit):
            continue
        unit_id = resolve_worker_unit_id(name, worker_unit_ids, live_cf_workers)
        if unit_id is None:
            continue
        worker_candidates.append((unit_id, name, commit))

    # Sort deterministically so input ordering can never change output.
    worker_candidates.sort()
    workers_seeded = 0
    for unit_id, _worker_name, commit in worker_candidates:
        existing = units.get(unit_id)
        if existing is not None and existing.get("last_released") is not None:
            continue
        if existing is None:
            units[unit_id] = {}
        units[unit_id]["last_released"] = {
            "sha": commit,
            "input_hash": None,
            "tag": "workers-json-baseline",
            "at": workers_at,
        }
        workers_seeded += 1

    # 3. Optionally seed missing binary/android baselines from GitHub Releases.
    releases_seeded = 0
    if releases_doc is not None:
        by_unit: dict[str, list[ReleaseCandidate]] = {}
        for rel in releases_doc:
            if not isinstance(rel, dict):
                continue
            if rel.get("draft") is True:
                continue
            tag_name = rel.get("tag_name")
            if not isinstance(tag_name, str) or not tag_name:
                continue
            rule = match_release_rule(tag_name)
            if rule is None:
                continue
            unit_id, priority = rule
            if unit_id not in all_unit_ids:
                continue
            sha = rel.get("target_commitish")
            if not is_valid_sha40(sha):
                continue
            published_at = rel.get("published_at")
            created_at = rel.get("created_at")
            if isinstance(published_at, str) and published_at.strip():
                at_val = published_at.strip()
            elif isinstance(created_at, str) and created_at.strip():
                at_val = created_at.strip()
            else:
                at_val = DEFAULT_AT
            sort_ts = parse_iso_timestamp(at_val)
            if sort_ts is None:
                sort_ts = 0.0
            by_unit.setdefault(unit_id, []).append(
                ReleaseCandidate(
                    unit_id=unit_id,
                    priority=priority,
                    sort_ts=sort_ts,
                    tag_name=tag_name,
                    sha=sha,
                    at=at_val,
                )
            )

        for unit_id in sorted(by_unit):
            existing = units.get(unit_id)
            if existing is not None and existing.get("last_released") is not None:
                continue
            best = max(
                by_unit[unit_id],
                key=lambda c: (-c.priority, c.sort_ts, c.tag_name),
            )
            if existing is None:
                units[unit_id] = {}
            units[unit_id]["last_released"] = {
                "sha": best.sha,
                "input_hash": None,
                "tag": best.tag_name,
                "at": best.at,
            }
            releases_seeded += 1

    diagnostics: list[Any] = copy.deepcopy(raw_diagnostics)
    diagnostics.append(
        {
            "code": "baseline-seeded-workers-json",
            "unit": None,
            "detail": f"seeded {workers_seeded} baseline(s) from workers-json",
        }
    )
    if releases_doc is not None:
        diagnostics.append(
            {
                "code": "baseline-seeded-github-releases",
                "unit": None,
                "detail": f"seeded {releases_seeded} baseline(s) from github-releases",
            }
        )

    out: dict[str, Any] = {
        "schema": RECORDS_SCHEMA,
        "ledger_tip": ledger_tip,
        "units": {uid: units[uid] for uid in sorted(units)},
        "diagnostics": diagnostics,
    }
    if has_generated_at:
        out["generated_at"] = generated_at
    return out


class _SingleNonEmptyAction(argparse.Action):
    """Reject duplicate single-value flags and empty/whitespace values."""

    def __call__(
        self,
        parser: argparse.ArgumentParser,
        namespace: argparse.Namespace,
        values: Any,
        option_string: str | None = None,
    ) -> None:
        seen: set[str] = getattr(namespace, "_seen_options", set())
        if self.dest in seen:
            parser.error(f"duplicate option: {option_string or self.dest}")
        if not isinstance(values, str) or not values.strip():
            parser.error(f"option {option_string or self.dest} must not be empty")
        seen.add(self.dest)
        setattr(namespace, "_seen_options", seen)
        setattr(namespace, self.dest, values)


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="seed_delivery_baselines.py",
        description=(
            "Seed missing deploy-records/v1 baselines from workers.json and "
            "optional GitHub Releases while preserving existing ledger entries."
        ),
        allow_abbrev=False,
    )
    parser.add_argument(
        "--registry",
        required=True,
        action=_SingleNonEmptyAction,
        metavar="PATH",
        help="Path to deploy/units.json (deploy-units/v1)",
    )
    parser.add_argument(
        "--workers-json",
        required=True,
        action=_SingleNonEmptyAction,
        metavar="PATH",
        help="Path to pm-stack/platform/workers.json",
    )
    parser.add_argument(
        "--ledger-records",
        required=True,
        action=_SingleNonEmptyAction,
        metavar="PATH",
        help="Path to existing deploy-records/v1 JSON from refs/fleet/ledger",
    )
    parser.add_argument(
        "--releases-json",
        default=None,
        action=_SingleNonEmptyAction,
        metavar="PATH",
        help="Optional path to GitHub Releases API JSON array",
    )
    parser.add_argument(
        "--out",
        required=True,
        action=_SingleNonEmptyAction,
        metavar="PATH",
        help="Output path for seeded deploy-records/v1 JSON",
    )
    return parser


def write_json_atomic(path: Path, payload: dict[str, Any]) -> None:
    """Write deterministic sorted JSON to `path` atomically."""
    encoded = json.dumps(payload, indent=2, sort_keys=True) + "\n"
    parent = path.parent
    parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(prefix=f".{path.name}.", dir=str(parent))
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as fh:
            fh.write(encoded)
        os.replace(tmp_name, path)
    except Exception:
        try:
            os.unlink(tmp_name)
        except OSError:
            pass
        raise


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)

    try:
        registry = load_json_file(Path(args.registry), "registry")
        workers_doc = load_json_file(Path(args.workers_json), "workers-json")
        ledger_doc = load_json_file(
            Path(args.ledger_records), "ledger-records", reject_duplicate_keys=True
        )
        releases_doc = (
            load_json_file(Path(args.releases_json), "releases-json")
            if args.releases_json is not None
            else None
        )
        result = seed_baselines(registry, workers_doc, ledger_doc, releases_doc)
        write_json_atomic(Path(args.out), result)
    except InputError as exc:
        print(f"seed_delivery_baselines: error: {exc}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
