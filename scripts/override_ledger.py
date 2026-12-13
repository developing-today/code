#!/usr/bin/env python3
"""Home Manager override ledger — record + fail-closed validation (#18342 slice 1).

Oracle: the design of record
`doc/2026-11-24T06-25-30Z_design_auto-update-system/` section 3.2 (U4).
Applying a home-manager override writes a ledger entry in the same action;
the entry states what changed (unit / package / config), where (host,
user, path), why, the issue link, when, and a verification probe that
proves the fix is live.

This CLI provides the record schema, fail-closed validation, and a
Home Manager switch wrapper that records before applying. The pre-switch
gate, reapply/rectify, post-switch probe closure and the three-cycle
escalation sequence after U2 (#18338) lands its rebuild/switch engine;
they are NOT implemented here and this module never pretends to run them.

Form (picked by this slice, per section 3.2's delegation to U4): one
small JSON file per override under `nixos/overrides/`, named
`<timestamp>-<slug>.json`. A single ledger file was rejected: concurrent
applies from two hosts would rewrite the same file, and a malformed entry
must not be able to hide inside an otherwise-parseable document.

Fail-closed contract:
  - `validate_record` rejects any record that is missing a required
    field, carries an unknown field, has a wrong-typed or out-of-enum
    value, a non-ISO-8601 timestamp, an issue reference that is neither
    a `#N` nor a GitHub issue URL, or a probe that cannot in principle
    verify anything (unknown kind, empty target, empty expected value).
  - `append_record` validates BEFORE writing, refuses to overwrite an
    existing entry file, and writes via a temp file + rename so a
    crashed apply never leaves a half-written entry.
  - `load_ledger` parses every `*.json` entry in the ledger directory;
    ANY malformed file or invalid record raises `LedgerError` — entries
    are never silently skipped, because a skipped entry is exactly how a
    live fix gets silently reverted later.

CLI:
  override_ledger.py record --ledger-dir PATH --record PATH|-
      Validate a JSON record and append it as a new entry file.
  override_ledger.py apply --ledger-dir PATH --record PATH -- switch [ARGS...]
      Validate and record before running `home-manager switch`.
  override_ledger.py validate --ledger-dir PATH
      Load the whole ledger fail-closed; print the entry count.
  override_ledger.py list --ledger-dir PATH [--open-only]
      Load fail-closed and print entries as JSON lines.

Exit codes: 0 ok, 1 ledger/validation failure, 2 usage error (argparse).
"""

from __future__ import annotations

import argparse
import json
import pathlib
import re
import shutil
import subprocess
import sys
from datetime import datetime

DEFAULT_LEDGER_DIR = pathlib.Path("nixos/overrides")

CHANGED_KINDS = ("unit", "package", "config")
PROBE_KINDS = ("version", "file-hash", "behaviour")
STATUSES = ("open", "closed")

REQUIRED_FIELDS = {
    "changed",
    "host",
    "user",
    "path",
    "reason",
    "issue",
    "timestamp",
    "probe",
}
OPTIONAL_FIELDS = {"status", "cycles_open", "closed_reason"}
ALL_FIELDS = REQUIRED_FIELDS | OPTIONAL_FIELDS

_ISSUE_RE = re.compile(r"^#\d+$")
_ISSUE_URL_RE = re.compile(r"^https://github\.com/[^/]+/[^/]+/issues/\d+$")
_SLUG_RE = re.compile(r"[^a-z0-9]+")


class LedgerError(Exception):
    """Any ledger problem. Always fatal to the caller (fail closed)."""


def _require_str(record: dict, field: str) -> str:
    value = record.get(field)
    if not isinstance(value, str) or not value.strip():
        raise LedgerError(f"record field {field!r} must be a non-empty string")
    return value


def validate_record(record: object) -> dict:
    """Return the record unchanged if valid; raise LedgerError otherwise."""
    if not isinstance(record, dict):
        raise LedgerError("record must be a JSON object")
    unknown = set(record) - ALL_FIELDS
    if unknown:
        raise LedgerError(f"record has unknown fields: {sorted(unknown)}")
    missing = REQUIRED_FIELDS - set(record)
    if missing:
        raise LedgerError(f"record is missing required fields: {sorted(missing)}")

    changed = record["changed"]
    if not isinstance(changed, dict):
        raise LedgerError("record field 'changed' must be an object")
    if set(changed) - {"kind", "name", "detail"}:
        raise LedgerError("changed has unknown fields")
    if changed.get("kind") not in CHANGED_KINDS:
        raise LedgerError(
            f"changed.kind must be one of {CHANGED_KINDS}, got {changed.get('kind')!r}"
        )
    if not isinstance(changed.get("name"), str) or not changed["name"].strip():
        raise LedgerError("changed.name must be a non-empty string")
    if "detail" in changed and not isinstance(changed["detail"], str):
        raise LedgerError("changed.detail must be a string when present")

    for field in ("host", "user", "path", "reason"):
        _require_str(record, field)

    issue = _require_str(record, "issue")
    if not (_ISSUE_RE.match(issue) or _ISSUE_URL_RE.match(issue)):
        raise LedgerError(
            f"issue must be a '#N' reference or a GitHub issue URL, got {issue!r}"
        )

    timestamp = _require_str(record, "timestamp")
    try:
        parsed = datetime.fromisoformat(timestamp.replace("Z", "+00:00"))
    except ValueError as exc:
        raise LedgerError(f"timestamp is not ISO-8601: {timestamp!r}") from exc
    if parsed.tzinfo is None:
        raise LedgerError("timestamp must carry a timezone offset")

    probe = record["probe"]
    if not isinstance(probe, dict):
        raise LedgerError("record field 'probe' must be an object")
    if set(probe) - {"kind", "target", "expected"}:
        raise LedgerError("probe has unknown fields")
    if probe.get("kind") not in PROBE_KINDS:
        raise LedgerError(
            f"probe.kind must be one of {PROBE_KINDS}, got {probe.get('kind')!r}"
        )
    for field in ("target", "expected"):
        value = probe.get(field)
        if not isinstance(value, str) or not value.strip():
            raise LedgerError(f"probe.{field} must be a non-empty string")

    status = record.get("status", "open")
    if status not in STATUSES:
        raise LedgerError(f"status must be one of {STATUSES}, got {status!r}")
    cycles = record.get("cycles_open", 0)
    if not isinstance(cycles, int) or isinstance(cycles, bool) or cycles < 0:
        raise LedgerError("cycles_open must be a non-negative integer")
    if "closed_reason" in record and not isinstance(record["closed_reason"], str):
        raise LedgerError("closed_reason must be a string when present")
    return record


def entry_filename(record: dict) -> str:
    """Deterministic entry filename for a validated record."""
    stamp = record["timestamp"].replace(":", "").replace("+00:00", "Z")
    slug = _SLUG_RE.sub("-", record["changed"]["name"].lower()).strip("-")
    return f"{stamp}-{record['host']}-{slug}.json"


def append_record(ledger_dir: pathlib.Path, record: object) -> pathlib.Path:
    """Validate, then append `record` as a new entry file. Never overwrites."""
    validate_record(record)
    ledger_dir.mkdir(parents=True, exist_ok=True)
    target = ledger_dir / entry_filename(record)
    if target.exists():
        raise LedgerError(f"ledger entry already exists: {target.name}")
    tmp = target.with_suffix(".json.tmp")
    tmp.write_text(json.dumps(record, indent=2, sort_keys=True) + "\n")
    tmp.rename(target)
    return target


def load_ledger(ledger_dir: pathlib.Path) -> list[dict]:
    """Load every entry fail-closed: any bad file raises LedgerError."""
    if not ledger_dir.is_dir():
        raise LedgerError(f"ledger directory does not exist: {ledger_dir}")
    records = []
    for path in sorted(ledger_dir.glob("*.json")):
        try:
            record = json.loads(path.read_text())
        except (OSError, json.JSONDecodeError) as exc:
            raise LedgerError(f"unparseable ledger entry {path.name}: {exc}") from exc
        try:
            validate_record(record)
        except LedgerError as exc:
            raise LedgerError(f"invalid ledger entry {path.name}: {exc}") from exc
        records.append(record)
    return records


def apply_with_home_manager(
    ledger_dir: pathlib.Path,
    record: object,
    switch_args: list[str],
) -> tuple[pathlib.Path, int]:
    """Record first so a partial or uncertain switch cannot go untracked.

    A failed switch retains the open record. Home Manager can apply some
    changes before returning non-zero, so deleting the record here could
    make a live fix invisible to the later rebuild gate.
    """
    if not switch_args or switch_args[0] != "switch":
        raise LedgerError("apply requires a Home Manager 'switch' command")
    validate_record(record)
    if ledger_dir.exists():
        load_ledger(ledger_dir)
    executable = shutil.which("home-manager")
    if executable is None:
        raise LedgerError(
            "home-manager is not available on PATH; no override was applied"
        )
    written = append_record(ledger_dir, record)
    try:
        result = subprocess.run([executable, *switch_args], check=False)
    except OSError as exc:
        raise LedgerError(
            f"could not start Home Manager switch; record retained at {written}: {exc}"
        ) from exc
    return written, result.returncode


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command", required=True)
    raw_argv = list(sys.argv[1:] if argv is None else argv)
    parse_argv = raw_argv
    switch_args: list[str] = []
    if raw_argv and raw_argv[0] == "apply":
        if "--" not in raw_argv:
            if "--help" not in raw_argv and "-h" not in raw_argv:
                parser.error("apply requires '--' before Home Manager switch arguments")
        else:
            separator = raw_argv.index("--")
            parse_argv = raw_argv[:separator]
            switch_args = raw_argv[separator + 1 :]
            if not switch_args or switch_args[0] != "switch":
                parser.error(
                    "apply requires a Home Manager 'switch' command after '--'"
                )

    p_record = sub.add_parser("record", help="validate + append one record")
    p_record.add_argument("--ledger-dir", type=pathlib.Path, default=DEFAULT_LEDGER_DIR)
    p_record.add_argument("--record", required=True, help="JSON file, or - for stdin")

    p_apply = sub.add_parser(
        "apply", help="record an override, then run Home Manager switch"
    )
    p_apply.add_argument("--ledger-dir", type=pathlib.Path, default=DEFAULT_LEDGER_DIR)
    p_apply.add_argument(
        "--record", required=True, help="JSON record file to validate and append"
    )

    p_validate = sub.add_parser("validate", help="load the ledger fail-closed")
    p_validate.add_argument(
        "--ledger-dir", type=pathlib.Path, default=DEFAULT_LEDGER_DIR
    )

    p_list = sub.add_parser("list", help="print ledger entries as JSON lines")
    p_list.add_argument("--ledger-dir", type=pathlib.Path, default=DEFAULT_LEDGER_DIR)
    p_list.add_argument("--open-only", action="store_true")

    args = parser.parse_args(parse_argv)
    if args.command == "apply":
        args.switch_args = switch_args
    try:
        if args.command == "record":
            raw = (
                sys.stdin.read()
                if args.record == "-"
                else pathlib.Path(args.record).read_text()
            )
            try:
                record = json.loads(raw)
            except json.JSONDecodeError as exc:
                raise LedgerError(f"record is not valid JSON: {exc}") from exc
            written = append_record(args.ledger_dir, record)
            print(f"recorded {written}")
        elif args.command == "apply":
            try:
                record = json.loads(pathlib.Path(args.record).read_text())
            except (OSError, json.JSONDecodeError) as exc:
                raise LedgerError(f"record could not be read as JSON: {exc}") from exc
            written, status = apply_with_home_manager(
                args.ledger_dir,
                record,
                args.switch_args,
            )
            if status == 0:
                print(f"Home Manager switch applied; recorded {written}")
            else:
                print(
                    f"Home Manager switch exited {status}; record retained at {written}",
                    file=sys.stderr,
                )
            return status
        elif args.command == "validate":
            records = load_ledger(args.ledger_dir)
            print(f"ledger ok: {len(records)} entries")
        elif args.command == "list":
            for record in load_ledger(args.ledger_dir):
                if args.open_only and record.get("status", "open") != "open":
                    continue
                print(json.dumps(record, sort_keys=True))
    except LedgerError as exc:
        print(f"override_ledger: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
