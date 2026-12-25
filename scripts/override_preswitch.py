#!/usr/bin/env python3
"""Home Manager override pre-switch gate — standalone unit (#18342 slice 2).

Oracle: the design of record
`doc/2026-11-24T06-25-30Z_design_auto-update-system/` section 3.2 (U4),
acceptance criteria 2, 3 and the surfacing half of 5 on #18342.

Before a rebuild switches a host to a candidate generation, the gate
reads every open override-ledger entry (slice 1:
`scripts/override_ledger.py`, loaded fail-closed) and decides, per
entry, whether the candidate would silently undo the recorded live
fix:

  absorbed     the candidate expresses the same change (kind + name +
               path) with the same probe — the flake now carries the
               fix, so the switch may proceed for this entry.
  reapply      the candidate does not express the change, but a
               reapply plan names it — the switch path reapplies the
               override after switching, so the fix is not lost.
  hold         the candidate does not express the change and no
               reapply plan names it (it would be removed), or the
               candidate expresses it with a different probe (it would
               diverge the recorded fix). A hold prevents the switch:
               the gate exits 3 and the report names the affected
               override and why. A held switch never silently reverts
               a live fix.
  out-of-scope the entry belongs to another host/user; the gate does
               not decide it.

An entry still open after three rebuild cycles (`cycles_open >= 3`)
that is not absorbed is surfaced in the report's `escalations` list
for attention, whether its decision is hold or reapply.

The candidate is described by a manifest JSON document:

  {"host": "amd-6", "user": "user",
   "expressed": [{"changed": {"kind": "unit", "name": "..."},
                  "path": "/home/user/...",
                  "probe": {"kind": "version", "target": "...",
                            "expected": "..."}}]}

The reapply plan is a JSON list of {"changed": {"kind", "name"},
"path"} objects naming the overrides the switch path will reapply.

Fail-closed contract: a malformed ledger (via slice 1's loader) or a
malformed manifest/plan raises `GateError` and the CLI exits 1 — no
decision is ever taken on unvalidated input. This module is the
standalone gate unit only: wiring it into the scheduled rebuild/switch
path is the U2 (#18338) integration, and post-switch probe closure
(acceptance criterion 4) belongs to that integration too.

CLI:
  override_preswitch.py check --ledger-dir PATH --manifest PATH
      [--reapply-plan PATH] [--report PATH]
      Print the JSON report; exit 0 (no holds), 3 (holds present),
      1 (ledger/manifest failure), 2 (usage error, argparse).
"""

from __future__ import annotations

import argparse
import importlib.util
import json
import pathlib
import sys

_HERE = pathlib.Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location(
    "override_ledger", _HERE / "override_ledger.py"
)
ledger = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(ledger)

ESCALATE_AFTER_CYCLES = 3

DECISIONS = ("absorbed", "reapply", "hold", "out-of-scope")


class GateError(Exception):
    """Any manifest/plan problem. Always fatal (fail closed)."""


def _change_key(change: object) -> tuple[str, str, str]:
    """(kind, name, path) identity of one expressed/ledger change."""
    if not isinstance(change, dict):
        raise GateError("change entry must be a JSON object")
    changed = change.get("changed")
    if not isinstance(changed, dict):
        raise GateError("change entry 'changed' must be an object")
    kind = changed.get("kind")
    name = changed.get("name")
    path = change.get("path")
    if kind not in ledger.CHANGED_KINDS:
        raise GateError(
            f"changed.kind must be one of {ledger.CHANGED_KINDS}, got {kind!r}"
        )
    if not isinstance(name, str) or not name.strip():
        raise GateError("changed.name must be a non-empty string")
    if not isinstance(path, str) or not path.strip():
        raise GateError("change entry 'path' must be a non-empty string")
    return (kind, name, path)


def _validate_probe(probe: object, where: str) -> dict:
    if not isinstance(probe, dict):
        raise GateError(f"{where}: 'probe' must be an object")
    if set(probe) - {"kind", "target", "expected"}:
        raise GateError(f"{where}: probe has unknown fields")
    if probe.get("kind") not in ledger.PROBE_KINDS:
        raise GateError(
            f"{where}: probe.kind must be one of {ledger.PROBE_KINDS}, got {probe.get('kind')!r}"
        )
    for field in ("target", "expected"):
        value = probe.get(field)
        if not isinstance(value, str) or not value.strip():
            raise GateError(f"{where}: probe.{field} must be a non-empty string")
    return probe


def validate_manifest(manifest: object) -> dict:
    """Return the manifest unchanged if valid; raise GateError otherwise."""
    if not isinstance(manifest, dict):
        raise GateError("manifest must be a JSON object")
    if set(manifest) - {"host", "user", "expressed"}:
        raise GateError(
            f"manifest has unknown fields: {sorted(set(manifest) - {'host', 'user', 'expressed'})}"
        )
    for field in ("host", "user"):
        value = manifest.get(field)
        if not isinstance(value, str) or not value.strip():
            raise GateError(f"manifest field {field!r} must be a non-empty string")
    expressed = manifest.get("expressed")
    if not isinstance(expressed, list):
        raise GateError("manifest 'expressed' must be a list")
    seen = set()
    for index, change in enumerate(expressed):
        key = _change_key(change)
        if key in seen:
            raise GateError(f"manifest expresses {key} twice")
        seen.add(key)
        _validate_probe(change.get("probe"), f"manifest expressed[{index}]")
    return manifest


def validate_reapply_plan(plan: object) -> set[tuple[str, str, str]]:
    """Return the set of (kind, name, path) keys the plan will reapply."""
    if plan is None:
        return set()
    if not isinstance(plan, list):
        raise GateError("reapply plan must be a JSON list")
    keys = set()
    for change in plan:
        keys.add(_change_key(change))
    return keys


def decide(
    records: list[dict], manifest: dict, reapply_keys: set[tuple[str, str, str]]
) -> dict:
    """Decide every open ledger entry against the candidate manifest."""
    validate_manifest(manifest)
    expressed = {}
    for change in manifest["expressed"]:
        expressed[_change_key(change)] = change

    decisions = []
    escalations = []
    holds = 0
    for record in records:
        if record.get("status", "open") != "open":
            continue
        key = (
            record["changed"]["kind"],
            record["changed"]["name"],
            record["path"],
        )
        cycles = record.get("cycles_open", 0)
        entry = {
            "changed": record["changed"],
            "path": record["path"],
            "host": record["host"],
            "user": record["user"],
            "issue": record["issue"],
            "cycles_open": cycles,
        }
        if record["host"] != manifest["host"] or record["user"] != manifest["user"]:
            entry["decision"] = "out-of-scope"
            entry["reason"] = (
                f"entry is for {record['user']}@{record['host']}, "
                f"candidate is for {manifest['user']}@{manifest['host']}"
            )
            decisions.append(entry)
            continue
        candidate = expressed.get(key)
        if candidate is not None and candidate["probe"] == record["probe"]:
            entry["decision"] = "absorbed"
            entry["reason"] = (
                "candidate expresses the recorded change with the same probe"
            )
        elif candidate is not None:
            entry["decision"] = "hold"
            entry["reason"] = (
                "candidate expresses the change with a different probe "
                f"(ledger expects {record['probe']['expected']!r} on "
                f"{record['probe']['target']!r}; candidate expects "
                f"{candidate['probe']['expected']!r}) — switching would diverge the recorded fix"
            )
        elif key in reapply_keys:
            entry["decision"] = "reapply"
            entry["reason"] = (
                "candidate does not express the change; the reapply plan names it"
            )
        else:
            entry["decision"] = "hold"
            entry["reason"] = (
                "candidate does not express the recorded change and no "
                "reapply plan names it — switching would remove the live fix"
            )
        if entry["decision"] == "hold":
            holds += 1
        entry["escalated"] = bool(
            cycles >= ESCALATE_AFTER_CYCLES and entry["decision"] != "absorbed"
        )
        if entry["escalated"]:
            escalations.append(entry)
        decisions.append(entry)

    return {
        "host": manifest["host"],
        "user": manifest["user"],
        "decisions": decisions,
        "holds": holds,
        "escalations": escalations,
        "switch_allowed": holds == 0,
    }


def _load_json(path: pathlib.Path, what: str) -> object:
    try:
        return json.loads(path.read_text())
    except (OSError, json.JSONDecodeError) as exc:
        raise GateError(f"{what} is not readable JSON ({path}): {exc}") from exc


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command", required=True)

    p_check = sub.add_parser(
        "check", help="decide open entries against a candidate manifest"
    )
    p_check.add_argument(
        "--ledger-dir", type=pathlib.Path, default=ledger.DEFAULT_LEDGER_DIR
    )
    p_check.add_argument("--manifest", type=pathlib.Path, required=True)
    p_check.add_argument("--reapply-plan", type=pathlib.Path)
    p_check.add_argument(
        "--report", type=pathlib.Path, help="also write the JSON report here"
    )

    args = parser.parse_args(argv)
    try:
        if args.command == "check":
            records = ledger.load_ledger(args.ledger_dir)
            manifest = _load_json(args.manifest, "manifest")
            plan = (
                _load_json(args.reapply_plan, "reapply plan")
                if args.reapply_plan
                else None
            )
            report = decide(records, manifest, validate_reapply_plan(plan))
            text = json.dumps(report, indent=2, sort_keys=True) + "\n"
            if args.report:
                args.report.write_text(text)
            print(text, end="")
            return 0 if report["switch_allowed"] else 3
    except (ledger.LedgerError, GateError) as exc:
        print(f"override_preswitch: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
