#!/usr/bin/env python3
"""Generate and verify the machine-checked Fleet delivery migration checklist.

Reads `deploy/units.json` (`deploy-units/v1`) and an optional
`fleet.delivery-evidence/v1` JSON file (matching
`scripts/delivery_evidence.schema.json`), and emits a deterministic Markdown
migration checklist table covering every registered unit ID.

Evidence status policy (fail-closed):
  - `verified`      ONLY when `--evidence` provides concrete backing:
                    at least one `unit_record` with `outcome == "released"`,
                    a 40-hex `sha`, a `sha256:<64-hex>` `artifact_digest`,
                    non-empty `checks` all with `conclusion == "success"`,
                    empty `disagreements`, non-null `live_verify` with
                    `agrees == true`, and no disagreeing tag attestations.
  - `blocked-hands` unit has `migration.status == "external-source"`, or an
                    evidence record indicates `blocked` / references a
                    `blocked-hands` proof.
  - `in-progress`   unit has `migration.status == "wrapper"`, or evidence
                    records exist that are incomplete/failed/carried-forward/
                    planned-only/refused/verify-failed/disagreeing.
  - `pending`       no evidence record and `migration.status` is not yet
                    started or wrapped.

Never marks a unit `verified` merely because a workflow file or wrapper exists.

Argument contract (#3352):
  Every argument is declared below and parsed strictly before any file read or
  write. Unknown flags, abbreviated flags, duplicate single-value options,
  valueless or empty options, stray positionals, and combining `--out` with
  `--check` are usage errors naming the offending argument (exit 2). Both
  `--opt value` and `--opt=value` are accepted identically.

Exit codes:
  0  checklist generated cleanly, or `--check` passed with zero discrepancies
  1  `--check` failed (missing, extra, duplicate, or mismatched checklist rows)
  2  usage error or invalid/unreadable input JSON

Usage:
  python3 -I scripts/delivery_checklist.py --registry deploy/units.json \\
      [--evidence evidence.json] [--out doc/fleet/migration-checklist.md]
  python3 -I scripts/delivery_checklist.py --check doc/fleet/migration-checklist.md \\
      --registry deploy/units.json [--evidence evidence.json]
"""

from __future__ import annotations

import collections
import dataclasses
import json
import re
import sys
from pathlib import Path
from typing import Any

BEGIN_MARKER = "<!-- BEGIN:unit-checklist -->"
END_MARKER = "<!-- END:unit-checklist -->"

EXPECTED_REGISTRY_SCHEMA = "deploy-units/v1"
EXPECTED_EVIDENCE_SCHEMA = "fleet.delivery-evidence/v1"

RE_SHA40 = re.compile(r"^[0-9a-f]{40}$")
RE_DIGEST = re.compile(r"^sha256:[0-9a-f]{64}$")
RE_TABLE_UNIT_ROW = re.compile(r"^\|\s*`([^`]+)`\s*\|")

VALUE_OPTIONS = frozenset({"--registry", "--evidence", "--out", "--check"})
BOOL_OPTIONS = frozenset({"-h", "--help"})

EVIDENCE_STATUS_ORDER = ("verified", "in-progress", "blocked-hands", "pending")
REPO_BASE_URL = "https://github.com/developing-today/code"


class UsageError(Exception):
    """Raised on any command-line contract violation (exit 2)."""


class InputError(Exception):
    """Raised on unreadable or schema-invalid input files (exit 2)."""


@dataclasses.dataclass(frozen=True)
class CliArgs:
    registry: Path
    evidence: Path | None
    out: Path | None
    check: Path | None
    show_help: bool = False


def usage_text() -> str:
    return (
        "usage: delivery_checklist.py --registry PATH [--evidence PATH] "
        "[--out PATH | --check PATH]\n"
        "\n"
        "Options:\n"
        "  --registry PATH   Path to deploy/units.json (deploy-units/v1)\n"
        "  --evidence PATH   Optional fleet.delivery-evidence/v1 JSON file\n"
        "  --out PATH        Write generated Markdown checklist to PATH (default: stdout)\n"
        "  --check PATH      Verify committed checklist at PATH matches registry/evidence\n"
        "  -h, --help        Show this help and exit\n"
    )


def parse_args(argv: list[str]) -> CliArgs:
    """Strictly parse argv per #3352 before any I/O."""
    values: dict[str, str] = {}
    show_help = False
    i = 0
    while i < len(argv):
        token = argv[i]
        if token in BOOL_OPTIONS:
            if len(argv) != 1:
                raise UsageError(
                    f"flag '{token}' cannot be combined with other arguments"
                )
            show_help = True
            i += 1
            continue
        if token == "--":
            if i + 1 < len(argv):
                raise UsageError(f"unexpected positional argument '{argv[i + 1]}'")
            raise UsageError("unexpected bare '--' terminator")

        opt_name: str | None = None
        opt_val: str | None = None
        if token.startswith("--"):
            if "=" in token:
                opt_name, opt_val = token.split("=", 1)
                if opt_name not in VALUE_OPTIONS:
                    raise UsageError(f"unknown option '{opt_name}'")
                if opt_val == "":
                    raise UsageError(f"option '{opt_name}' requires a non-empty value")
            elif token in VALUE_OPTIONS:
                opt_name = token
                if i + 1 >= len(argv):
                    raise UsageError(f"option '{opt_name}' requires a value")
                nxt = argv[i + 1]
                if nxt == "" or nxt.startswith("-"):
                    raise UsageError(
                        f"option '{opt_name}' requires a non-empty value (got '{nxt}')"
                    )
                opt_val = nxt
                i += 1
            else:
                raise UsageError(f"unknown option '{token}'")
        elif token.startswith("-"):
            raise UsageError(f"unknown option '{token}'")
        else:
            raise UsageError(f"unexpected positional argument '{token}'")

        if opt_name in values:
            raise UsageError(f"duplicate option '{opt_name}'")
        assert opt_val is not None
        values[opt_name] = opt_val
        i += 1

    if show_help:
        return CliArgs(
            registry=Path("deploy/units.json"),
            evidence=None,
            out=None,
            check=None,
            show_help=True,
        )

    if "--registry" not in values:
        raise UsageError("missing required option '--registry'")
    if "--out" in values and "--check" in values:
        raise UsageError("options '--out' and '--check' are mutually exclusive")

    return CliArgs(
        registry=Path(values["--registry"]),
        evidence=Path(values["--evidence"]) if "--evidence" in values else None,
        out=Path(values["--out"]) if "--out" in values else None,
        check=Path(values["--check"]) if "--check" in values else None,
    )


def _read_json(path: Path, label: str) -> Any:
    try:
        raw = path.read_text(encoding="utf-8")
    except OSError as exc:
        raise InputError(f"cannot read {label} '{path}': {exc}") from exc
    try:
        return json.loads(raw)
    except json.JSONDecodeError as exc:
        raise InputError(f"invalid JSON in {label} '{path}': {exc}") from exc


def load_registry(path: Path) -> dict[str, Any]:
    data = _read_json(path, "registry")
    if not isinstance(data, dict):
        raise InputError(f"registry '{path}' must be a JSON object")
    schema = data.get("schema")
    if schema != EXPECTED_REGISTRY_SCHEMA:
        raise InputError(
            f"registry '{path}' schema must be '{EXPECTED_REGISTRY_SCHEMA}', got {schema!r}"
        )
    units = data.get("units")
    if not isinstance(units, list) or not units:
        raise InputError(f"registry '{path}' must contain a non-empty 'units' array")

    seen: set[str] = set()
    for idx, unit in enumerate(units):
        if not isinstance(unit, dict):
            raise InputError(f"registry unit[{idx}] must be an object")
        uid = unit.get("id")
        if not isinstance(uid, str) or not uid.strip():
            raise InputError(f"registry unit[{idx}] missing valid 'id'")
        if uid in seen:
            raise InputError(f"duplicate unit id '{uid}' in registry '{path}'")
        seen.add(uid)
        for req in ("kind", "owner", "destination", "migration"):
            if req not in unit or unit[req] is None:
                raise InputError(
                    f"registry unit '{uid}' missing required field '{req}'"
                )
    return data


def load_evidence(path: Path) -> tuple[dict[str, list[dict[str, Any]]], set[str]]:
    data = _read_json(path, "evidence")
    if not isinstance(data, dict):
        raise InputError(f"evidence '{path}' must be a JSON object")
    schema = data.get("schema")
    if schema != EXPECTED_EVIDENCE_SCHEMA:
        raise InputError(
            f"evidence '{path}' schema must be '{EXPECTED_EVIDENCE_SCHEMA}', got {schema!r}"
        )
    raw_units = data.get("units")
    if not isinstance(raw_units, list):
        raise InputError(f"evidence '{path}' must contain a 'units' array")

    blocked_proofs: set[str] = set()
    proofs = data.get("proofs")
    if isinstance(proofs, list):
        for proof in proofs:
            if isinstance(proof, dict) and proof.get("status") == "blocked-hands":
                pid = proof.get("id")
                if isinstance(pid, str):
                    blocked_proofs.add(pid)

    by_unit: dict[str, list[dict[str, Any]]] = collections.defaultdict(list)
    for idx, rec in enumerate(raw_units):
        if not isinstance(rec, dict):
            raise InputError(f"evidence units[{idx}] must be an object")
        if rec.get("schema") != EXPECTED_EVIDENCE_SCHEMA:
            raise InputError(
                f"evidence units[{idx}] schema must be '{EXPECTED_EVIDENCE_SCHEMA}', "
                f"got {rec.get('schema')!r}"
            )
        uid = rec.get("unit")
        if not isinstance(uid, str) or not uid.strip():
            raise InputError(f"evidence units[{idx}] missing valid 'unit'")
        by_unit[uid].append(rec)

    # Also include unit records nested inside proofs[] (avoid double-counting exact dupes).
    if isinstance(proofs, list):
        for proof in proofs:
            if not isinstance(proof, dict):
                continue
            nested = proof.get("units")
            if not isinstance(nested, list):
                continue
            for rec in nested:
                if not isinstance(rec, dict):
                    continue
                if rec.get("schema") != EXPECTED_EVIDENCE_SCHEMA:
                    raise InputError(
                        f"evidence proof '{proof.get('id')}' nested unit record has invalid schema "
                        f"{rec.get('schema')!r}"
                    )
                uid = rec.get("unit")
                if not isinstance(uid, str) or not uid.strip():
                    continue
                if rec not in by_unit[uid]:
                    by_unit[uid].append(rec)

    return dict(by_unit), blocked_proofs


def is_verified_record(rec: dict[str, Any]) -> bool:
    """Return True strictly iff `rec` carries complete, agreeing release evidence."""
    if rec.get("outcome") != "released":
        return False
    sha = rec.get("sha")
    if not isinstance(sha, str) or not RE_SHA40.match(sha):
        return False
    digest = rec.get("artifact_digest")
    if not isinstance(digest, str) or not RE_DIGEST.match(digest):
        return False
    checks = rec.get("checks")
    if not isinstance(checks, list) or not checks:
        return False
    for chk in checks:
        if not isinstance(chk, dict) or chk.get("conclusion") != "success":
            return False
    disagreements = rec.get("disagreements")
    if not isinstance(disagreements, list) or len(disagreements) > 0:
        return False
    live_verify = rec.get("live_verify")
    if not isinstance(live_verify, dict) or live_verify.get("agrees") is not True:
        return False
    tags = rec.get("tags")
    if isinstance(tags, list):
        for tag in tags:
            if not isinstance(tag, dict):
                return False
            att = tag.get("attestation")
            if not isinstance(att, dict) or att.get("agrees") is not True:
                return False
    return True


def _format_evidence_ref(rec: dict[str, Any]) -> str:
    sha = rec.get("sha")
    short_sha = sha[:7] if isinstance(sha, str) and len(sha) >= 7 else "unknown"
    digest = rec.get("artifact_digest")
    short_digest = (
        f"sha256:{digest[7:15]}"
        if isinstance(digest, str) and RE_DIGEST.match(digest)
        else "no-digest"
    )
    proof = rec.get("proof")
    if isinstance(proof, str) and proof:
        return f"`{proof}` `{short_sha}` `{short_digest}`"
    return f"`{short_sha}` `{short_digest}`"


def classify_unit(
    unit: dict[str, Any],
    evidence_by_unit: dict[str, list[dict[str, Any]]],
    blocked_proofs: set[str],
) -> tuple[str, str]:
    """Return `(evidence_status, evidence_ref)` for a single registry unit."""
    uid = unit["id"]
    mig_status = str(unit["migration"].get("status", "not-started"))
    records = evidence_by_unit.get(uid, [])

    verified_recs = [r for r in records if is_verified_record(r)]
    if verified_recs:
        # Deterministic choice: sort by (sha, proof, artifact_digest).
        best = sorted(
            verified_recs,
            key=lambda r: (
                str(r.get("sha", "")),
                str(r.get("proof", "")),
                str(r.get("artifact_digest", "")),
            ),
        )[-1]
        return "verified", _format_evidence_ref(best)

    if mig_status == "external-source":
        return "blocked-hands", "external source"

    for rec in records:
        if rec.get("outcome") == "blocked" or rec.get("proof") in blocked_proofs:
            proof = rec.get("proof") or "blocked"
            return "blocked-hands", f"`{proof}` (blocked-hands)"

    if records:
        first = sorted(
            records,
            key=lambda r: (str(r.get("proof", "")), str(r.get("outcome", ""))),
        )[0]
        outcome = str(first.get("outcome", "unknown"))
        proof = str(first.get("proof", ""))
        if proof:
            return "in-progress", f"`{proof}` ({outcome})"
        return "in-progress", outcome

    if mig_status == "wrapper":
        return "in-progress", "legacy wrapper"

    return "pending", "—"


def _md_cell(value: str) -> str:
    """Escape pipe and newline characters for safe Markdown table cells."""
    return value.replace("\r", " ").replace("\n", " ").replace("|", "\\|").strip()


def _format_destination(dest: dict[str, Any]) -> str:
    cls = str(dest.get("class", "unknown"))
    env = dest.get("environment")
    if isinstance(env, str) and env:
        return f"`{cls}` / `{env}`"
    return f"`{cls}`"


def _format_deps(deps: list[Any]) -> str:
    clean = sorted(str(d) for d in deps if isinstance(d, str) and d)
    if not clean:
        return "—"
    return ", ".join(f"`{d}`" for d in clean)


def _format_issue(issue: Any) -> str:
    if isinstance(issue, int) and issue > 0:
        return f"[#{issue}]({REPO_BASE_URL}/issues/{issue})"
    return "—"


def render_checklist(
    registry: dict[str, Any],
    evidence_by_unit: dict[str, list[dict[str, Any]]],
    blocked_proofs: set[str],
    registry_label: str,
    evidence_label: str | None,
) -> str:
    units = sorted(registry["units"], key=lambda u: u["id"])
    exclusions = sorted(registry.get("exclusions", []), key=lambda e: e["id"])
    map_version = registry.get("map_version", "unknown")

    status_counts: collections.Counter[str] = collections.Counter()
    kind_counts: collections.Counter[str] = collections.Counter()
    rows: list[str] = []

    for unit in units:
        uid = unit["id"]
        kind = str(unit["kind"])
        owner = str(unit["owner"])
        mig_status = str(unit["migration"].get("status", "not-started"))
        issue = unit["migration"].get("issue")
        ev_status, ev_ref = classify_unit(unit, evidence_by_unit, blocked_proofs)

        status_counts[ev_status] += 1
        kind_counts[kind] += 1

        rows.append(
            "| "
            + " | ".join(
                [
                    f"`{_md_cell(uid)}`",
                    f"`{_md_cell(kind)}`",
                    _format_destination(unit["destination"]),
                    f"`{_md_cell(owner)}`",
                    _format_deps(unit.get("depends_on", [])),
                    f"`{_md_cell(mig_status)}`",
                    _format_issue(issue),
                    f"`{ev_status}`",
                    _md_cell(ev_ref),
                ]
            )
            + " |"
        )

    lines: list[str] = [
        "# Fleet Delivery Migration Checklist",
        "",
        "<!-- Generated by scripts/delivery_checklist.py — do not edit manually. -->",
        "",
        f"- **Registry:** `{registry_label}` (schema `{EXPECTED_REGISTRY_SCHEMA}`, `map_version={map_version}`)",
        f"- **Evidence input:** `{evidence_label}`"
        if evidence_label
        else "- **Evidence input:** `none` (no unit can be marked `verified` without concrete `fleet.delivery-evidence/v1` proof)",
        f"- **Total deployable units:** `{len(units)}`",
        f"- **Declared exclusions:** `{len(exclusions)}`",
        "- **Verify command:** `python3 -I scripts/delivery_checklist.py --check doc/fleet/migration-checklist.md --registry deploy/units.json`",
        "- **Architecture & ops:** [`doc/fleet/delivery-system.md`](delivery-system.md)",
        "",
        "## Evidence Status Summary",
        "",
        "| Evidence Status | Count | Meaning |",
        "| --- | ---: | --- |",
        f"| `verified` | {status_counts['verified']} | Backed by concrete `fleet.delivery-evidence/v1` record (`released`, 40-hex SHA, `sha256` digest, green checks, agreeing live verification, zero disagreements) |",
        f"| `in-progress` | {status_counts['in-progress']} | Legacy wrapper workflow exists, or partial/failed/carried-forward evidence present |",
        f"| `blocked-hands` | {status_counts['blocked-hands']} | External source outside this repo or blocked on a human/hands item |",
        f"| `pending` | {status_counts['pending']} | Not yet migrated or verified on the unified `fleet-delivery.yml` path |",
        "",
        "## Unit Kind Breakdown",
        "",
        "| Kind | Count |",
        "| --- | ---: |",
    ]
    for kind in sorted(kind_counts):
        lines.append(f"| `{kind}` | {kind_counts[kind]} |")

    lines.extend(
        [
            "",
            "## Deployable Units",
            "",
            BEGIN_MARKER,
            "| Unit ID | Kind | Destination | Owner | Dependencies | Migration Status | Issue | Evidence Status | Evidence Ref |",
            "| --- | --- | --- | --- | --- | --- | --- | --- | --- |",
            *rows,
            END_MARKER,
            "",
            "## Declared Exclusions (Non-Deployable)",
            "",
            "| Exclusion ID | Review By | Reason |",
            "| --- | --- | --- |",
        ]
    )
    for exc in exclusions:
        eid = _md_cell(str(exc["id"]))
        review = _md_cell(str(exc.get("review_by") or "—"))
        reason = _md_cell(str(exc["reason"]))
        lines.append(f"| `{eid}` | `{review}` | {reason} |")

    lines.extend(
        [
            "",
            "## Regeneration",
            "",
            "```bash",
            "# Without live evidence (all units honestly non-verified):",
            "python3 -I scripts/delivery_checklist.py --registry deploy/units.json --out doc/fleet/migration-checklist.md",
            "",
            "# With collected fleet.delivery-evidence/v1 JSON:",
            "python3 -I scripts/delivery_checklist.py --registry deploy/units.json --evidence evidence.json --out doc/fleet/migration-checklist.md",
            "",
            "# Verify committed checklist matches deploy/units.json:",
            "python3 -I scripts/delivery_checklist.py --check doc/fleet/migration-checklist.md --registry deploy/units.json",
            "```",
            "",
        ]
    )
    return "\n".join(lines)


def _extract_checklist_unit_ids(markdown: str) -> tuple[list[str], str | None]:
    """Extract unit IDs from the table between BEGIN/END markers."""
    start = markdown.find(BEGIN_MARKER)
    end = markdown.find(END_MARKER)
    if start == -1 or end == -1 or end < start:
        return [], f"missing or misordered '{BEGIN_MARKER}' / '{END_MARKER}' markers"
    block = markdown[start + len(BEGIN_MARKER) : end]
    ids: list[str] = []
    for line in block.splitlines():
        m = RE_TABLE_UNIT_ROW.match(line.strip())
        if m:
            ids.append(m.group(1))
    return ids, None


def _display_label(path: Path) -> str:
    """Return a stable, repo-relative POSIX label when inside cwd."""
    try:
        return path.resolve().relative_to(Path.cwd().resolve()).as_posix()
    except ValueError:
        return path.as_posix()


def check_checklist(
    check_path: Path,
    registry: dict[str, Any],
    evidence_by_unit: dict[str, list[dict[str, Any]]],
    blocked_proofs: set[str],
    registry_label: str,
    evidence_label: str | None,
) -> tuple[bool, list[str]]:
    errors: list[str] = []
    try:
        actual = check_path.read_text(encoding="utf-8")
    except OSError as exc:
        raise InputError(f"cannot read checklist '{check_path}': {exc}") from exc

    expected_ids = sorted(u["id"] for u in registry["units"])
    expected_set = set(expected_ids)

    actual_ids, marker_err = _extract_checklist_unit_ids(actual)
    if marker_err:
        errors.append(marker_err)
        return False, errors

    counts = collections.Counter(actual_ids)
    duplicates = sorted(uid for uid, n in counts.items() if n > 1)
    actual_set = set(actual_ids)
    missing = sorted(expected_set - actual_set)
    extra = sorted(actual_set - expected_set)

    if duplicates:
        errors.append(f"duplicate unit ID(s): {', '.join(duplicates)}")
    if missing:
        errors.append(f"missing unit ID(s) ({len(missing)}): {', '.join(missing)}")
    if extra:
        errors.append(f"extra unknown unit ID(s) ({len(extra)}): {', '.join(extra)}")

    expected_md = render_checklist(
        registry=registry,
        evidence_by_unit=evidence_by_unit,
        blocked_proofs=blocked_proofs,
        registry_label=registry_label,
        evidence_label=evidence_label,
    )
    if not errors and actual != expected_md:
        actual_lines = actual.splitlines()
        expected_lines = expected_md.splitlines()
        diffs: list[str] = []
        for idx in range(max(len(actual_lines), len(expected_lines))):
            a_line = actual_lines[idx] if idx < len(actual_lines) else "<EOF>"
            e_line = expected_lines[idx] if idx < len(expected_lines) else "<EOF>"
            if a_line != e_line:
                diffs.append(
                    f"line {idx + 1}:\n  actual:   {a_line}\n  expected: {e_line}"
                )
                if len(diffs) >= 5:
                    break
        errors.append(
            "checklist content differs from freshly rendered output:\n"
            + "\n".join(diffs)
        )

    return len(errors) == 0, errors


def main(argv: list[str] | None = None) -> int:
    raw_argv = list(sys.argv[1:] if argv is None else argv)
    try:
        args = parse_args(raw_argv)
    except UsageError as exc:
        print(f"error: {exc}\n{usage_text()}", file=sys.stderr)
        return 2

    if args.show_help:
        sys.stdout.write(usage_text())
        return 0

    try:
        registry = load_registry(args.registry)
        evidence_by_unit: dict[str, list[dict[str, Any]]] = {}
        blocked_proofs: set[str] = set()
        if args.evidence is not None:
            evidence_by_unit, blocked_proofs = load_evidence(args.evidence)
        reg_label = _display_label(args.registry)
        ev_label = _display_label(args.evidence) if args.evidence is not None else None

        if args.check is not None:
            ok, errors = check_checklist(
                check_path=args.check,
                registry=registry,
                evidence_by_unit=evidence_by_unit,
                blocked_proofs=blocked_proofs,
                registry_label=reg_label,
                evidence_label=ev_label,
            )
            if not ok:
                for err in errors:
                    print(f"FAIL: {err}", file=sys.stderr)
                return 1
            print(
                f"OK: {args.check} matches {len(registry['units'])} unit ID(s) in {args.registry} "
                f"(0 missing, 0 extra, 0 duplicate)"
            )
            return 0

        rendered = render_checklist(
            registry=registry,
            evidence_by_unit=evidence_by_unit,
            blocked_proofs=blocked_proofs,
            registry_label=reg_label,
            evidence_label=ev_label,
        )
        if args.out is not None:
            args.out.parent.mkdir(parents=True, exist_ok=True)
            args.out.write_text(rendered, encoding="utf-8")
            print(f"Wrote {args.out} ({len(registry['units'])} unit IDs)")
        else:
            sys.stdout.write(rendered)
        return 0
    except InputError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
