#!/usr/bin/env python3
"""Home Manager override post-switch probe closure — standalone unit (#18342 slice 3).

Oracle: the design of record
`doc/2026-11-24T06-25-30Z_design_auto-update-system/` section 3.2 (U4),
acceptance criteria 4 and 5 on #18342.

After a rebuild switches a host to a new generation, this unit reads
every open override-ledger entry (slice 1: `scripts/override_ledger.py`,
loaded fail-closed) against the probe results recorded for that switch
and decides, per entry, whether the recorded fix survived:

  close        the entry's probe ran against the new generation and
               passed with the probe the ledger recorded — the flake
               now expresses the override, so the entry is closed with
               the probe evidence as its `closed_reason`.
  keep-open    the probe failed, ran with a different probe than the
               ledger recorded, or did not run at all — the entry stays
               open and its `cycles_open` advances by one for this
               completed switch. A failed or missing probe NEVER closes
               an entry: closing on unverified evidence is exactly how
               a live fix gets silently reverted later.
  out-of-scope the entry belongs to another host/user; this switch
               does not decide it and its cycle count does not move.

An entry whose advanced `cycles_open` reaches three rebuild cycles
while still open is surfaced in the report's `escalations` list for
attention (acceptance criterion 5).

The probe results are described by a manifest JSON document:

  {"host": "amd-6", "user": "user", "generation": "<generation id>",
   "results": [{"changed": {"kind": "unit", "name": "..."},
                "path": "/home/user/...",
                "probe": {"kind": "version", "target": "...",
                          "expected": "..."},
                "outcome": "pass" | "fail",
                "observed": "...",
                "rectification": "absorbed" | "reapplied"}]}

`observed` is the value the probe actually saw; it is required on a
pass (a pass with no observed value is not evidence) and optional on
a fail. `rectification` is optional for compatibility, but only an explicit
`"absorbed"` value proves that the flake now expresses the fix. `"reapplied"`
or missing provenance keeps the entry open and advances its cycle count.
Passing `version` and `file-hash` results must match `expected` exactly,
without normalization; contradictory passes invalidate the entire manifest
before any ledger write. `behaviour` probes retain producer-defined pass/fail
semantics: their observation is evidence, not a literal expected value
comparison.

Fail-closed contract: a malformed ledger (via slice 1's loader) or a
malformed manifest raises `ProbeError` and the CLI exits 1 — no entry
is closed or advanced on unvalidated input. With `--apply`, the
decisions are written back to the ledger entry files (closed entries
gain `status: closed` + `closed_reason`; kept-open in-scope entries
gain their advanced `cycles_open`), each via temp file + rename;
without `--apply` the run is a report-only dry run.

This module is the standalone probe-closure unit only: wiring it into
the scheduled rebuild/switch path is the U2 (#18338) integration.

CLI:
  override_postswitch.py verify --ledger-dir PATH --manifest PATH
      [--apply] [--report PATH]
      Print the JSON report; exit 0 (every in-scope open entry
      closed), 2 (entries kept open, or usage error), 1
      (ledger/manifest failure).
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

DECISIONS = ("close", "keep-open", "out-of-scope")
OUTCOMES = ("pass", "fail")


class ProbeError(Exception):
    """Any manifest problem. Always fatal (fail closed)."""


def _change_key(change: object, where: str) -> tuple[str, str, str]:
    """(kind, name, path) identity of one probe result / ledger change."""
    if not isinstance(change, dict):
        raise ProbeError(f"{where}: result entry must be a JSON object")
    changed = change.get("changed")
    if not isinstance(changed, dict):
        raise ProbeError(f"{where}: 'changed' must be an object")
    kind = changed.get("kind")
    name = changed.get("name")
    path = change.get("path")
    if kind not in ledger.CHANGED_KINDS:
        raise ProbeError(
            f"{where}: changed.kind must be one of {ledger.CHANGED_KINDS}, got {kind!r}"
        )
    if not isinstance(name, str) or not name.strip():
        raise ProbeError(f"{where}: changed.name must be a non-empty string")
    if not isinstance(path, str) or not path.strip():
        raise ProbeError(f"{where}: 'path' must be a non-empty string")
    return (kind, name, path)


def _validate_probe(probe: object, where: str) -> dict:
    if not isinstance(probe, dict):
        raise ProbeError(f"{where}: 'probe' must be an object")
    if set(probe) - {"kind", "target", "expected"}:
        raise ProbeError(f"{where}: probe has unknown fields")
    if probe.get("kind") not in ledger.PROBE_KINDS:
        raise ProbeError(
            f"{where}: probe.kind must be one of {ledger.PROBE_KINDS}, got {probe.get('kind')!r}"
        )
    for field in ("target", "expected"):
        value = probe.get(field)
        if not isinstance(value, str) or not value.strip():
            raise ProbeError(f"{where}: probe.{field} must be a non-empty string")
    return probe


def validate_manifest(manifest: object) -> dict:
    """Return the manifest unchanged if valid; raise ProbeError otherwise."""
    if not isinstance(manifest, dict):
        raise ProbeError("manifest must be a JSON object")
    if set(manifest) - {"host", "user", "generation", "results"}:
        raise ProbeError(
            f"manifest has unknown fields: {sorted(set(manifest) - {'host', 'user', 'generation', 'results'})}"
        )
    for field in ("host", "user", "generation"):
        value = manifest.get(field)
        if not isinstance(value, str) or not value.strip():
            raise ProbeError(f"manifest field {field!r} must be a non-empty string")
    results = manifest.get("results")
    if not isinstance(results, list):
        raise ProbeError("manifest 'results' must be a list")
    seen = set()
    for index, result in enumerate(results):
        where = f"manifest results[{index}]"
        if not isinstance(result, dict):
            raise ProbeError(f"{where}: result must be a JSON object")
        if set(result) - {
            "changed",
            "path",
            "probe",
            "outcome",
            "observed",
            "rectification",
        }:
            raise ProbeError(f"{where}: result has unknown fields")
        rectification = result.get("rectification")
        if rectification is not None and rectification not in (
            "absorbed",
            "reapplied",
        ):
            raise ProbeError(
                f"{where}: rectification must be 'absorbed' or 'reapplied' when present"
            )
        key = _change_key(result, where)
        if key in seen:
            raise ProbeError(f"{where}: duplicate probe result for {key}")
        seen.add(key)
        _validate_probe(result.get("probe"), where)
        outcome = result.get("outcome")
        if outcome not in OUTCOMES:
            raise ProbeError(
                f"{where}: outcome must be one of {OUTCOMES}, got {outcome!r}"
            )
        observed = result.get("observed")
        if outcome == "pass" and (
            not isinstance(observed, str) or not observed.strip()
        ):
            raise ProbeError(f"{where}: a passing probe must record what it observed")
        if observed is not None and not isinstance(observed, str):
            raise ProbeError(f"{where}: observed must be a string when present")
        probe = result["probe"]
        if (
            outcome == "pass"
            and probe["kind"] in ("version", "file-hash")
            and observed != probe["expected"]
        ):
            raise ProbeError(
                f"{where}: passing {probe['kind']} probe observed {observed!r} "
                f"but expected {probe['expected']!r}"
            )
    return manifest


def decide(records: list[dict], manifest: dict) -> dict:
    """Decide every open ledger entry against the probe results."""
    validate_manifest(manifest)
    results = {}
    for result in manifest["results"]:
        results[_change_key(result, "manifest")] = result

    decisions = []
    escalations = []
    closed = 0
    kept_open = 0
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
                f"switch was for {manifest['user']}@{manifest['host']}"
            )
            entry["escalated"] = False
            decisions.append(entry)
            continue
        result = results.get(key)
        if (
            result is not None
            and result["outcome"] == "pass"
            and result["probe"] == record["probe"]
            and result.get("rectification") == "absorbed"
        ):
            entry["decision"] = "close"
            entry["reason"] = (
                f"probe passed on generation {manifest['generation']}: "
                f"{record['probe']['target']} observed {result['observed']!r}, "
                f"expected {record['probe']['expected']!r} — the flake now "
                "expresses the override"
            )
            entry["new_cycles_open"] = cycles
            entry["escalated"] = False
            closed += 1
        else:
            if result is None:
                why = "no probe result was recorded for this entry in the switch"
            elif (
                result["outcome"] == "pass"
                and result["probe"] == record["probe"]
                and result.get("rectification") != "absorbed"
            ):
                provenance = result.get("rectification")
                why = (
                    "no rectification provenance was recorded"
                    if provenance is None
                    else "the override was reapplied rather than absorbed by the flake"
                )
            elif result["outcome"] == "pass":
                why = (
                    "the recorded probe differs from the ledger probe "
                    f"(ledger expects {record['probe']['expected']!r} on "
                    f"{record['probe']['target']!r}; switch recorded "
                    f"{result['probe']['expected']!r} on "
                    f"{result['probe']['target']!r}) — a pass on a different "
                    "probe is not verification of this fix"
                )
            else:
                observed = result.get("observed")
                why = (
                    f"probe failed on generation {manifest['generation']}: "
                    f"{record['probe']['target']} expected "
                    f"{record['probe']['expected']!r}"
                    + (f", observed {observed!r}" if observed else "")
                )
            entry["decision"] = "keep-open"
            entry["reason"] = why + " — entry stays open"
            entry["new_cycles_open"] = cycles + 1
            entry["escalated"] = entry["new_cycles_open"] >= ESCALATE_AFTER_CYCLES
            kept_open += 1
            if entry["escalated"]:
                escalations.append(entry)
        decisions.append(entry)

    return {
        "host": manifest["host"],
        "user": manifest["user"],
        "generation": manifest["generation"],
        "decisions": decisions,
        "closed": closed,
        "kept_open": kept_open,
        "escalations": escalations,
        "all_verified": kept_open == 0,
    }


def _load_entries(ledger_dir: pathlib.Path) -> list[tuple[pathlib.Path, dict]]:
    """Load (path, record) pairs fail-closed, mirroring slice 1's loader."""
    if not ledger_dir.is_dir():
        raise ledger.LedgerError(f"ledger directory does not exist: {ledger_dir}")
    entries = []
    for path in sorted(ledger_dir.glob("*.json")):
        try:
            record = json.loads(path.read_text())
        except (OSError, json.JSONDecodeError) as exc:
            raise ledger.LedgerError(
                f"unparseable ledger entry {path.name}: {exc}"
            ) from exc
        try:
            ledger.validate_record(record)
        except ledger.LedgerError as exc:
            raise ledger.LedgerError(
                f"invalid ledger entry {path.name}: {exc}"
            ) from exc
        entries.append((path, record))
    return entries


def apply_decisions(entries: list[tuple[pathlib.Path, dict]], report: dict) -> None:
    """Write close / cycle-advance decisions back to the entry files."""
    by_key = {}
    for decision in report["decisions"]:
        key = (
            decision["changed"]["kind"],
            decision["changed"]["name"],
            decision["path"],
        )
        by_key[(decision["host"], decision["user"], key)] = decision
    for path, record in entries:
        if record.get("status", "open") != "open":
            continue
        key = (
            record["changed"]["kind"],
            record["changed"]["name"],
            record["path"],
        )
        decision = by_key.get((record["host"], record["user"], key))
        if decision is None or decision["decision"] == "out-of-scope":
            continue
        updated = dict(record)
        if decision["decision"] == "close":
            updated["status"] = "closed"
            updated["closed_reason"] = decision["reason"]
        else:
            updated["cycles_open"] = decision["new_cycles_open"]
        ledger.validate_record(updated)
        tmp = path.with_suffix(".json.tmp")
        tmp.write_text(json.dumps(updated, indent=2, sort_keys=True) + "\n")
        tmp.rename(path)


def _load_json(path: pathlib.Path, what: str) -> object:
    try:
        return json.loads(path.read_text())
    except (OSError, json.JSONDecodeError) as exc:
        raise ProbeError(f"{what} is not readable JSON ({path}): {exc}") from exc


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command", required=True)

    p_verify = sub.add_parser(
        "verify", help="decide open entries against probe results"
    )
    p_verify.add_argument(
        "--ledger-dir", type=pathlib.Path, default=ledger.DEFAULT_LEDGER_DIR
    )
    p_verify.add_argument("--manifest", type=pathlib.Path, required=True)
    p_verify.add_argument(
        "--apply", action="store_true", help="write decisions back to the ledger"
    )
    p_verify.add_argument(
        "--report", type=pathlib.Path, help="also write the JSON report here"
    )

    args = parser.parse_args(argv)
    try:
        if args.command == "verify":
            entries = _load_entries(args.ledger_dir)
            manifest = _load_json(args.manifest, "manifest")
            report = decide([record for _, record in entries], manifest)
            if args.apply:
                apply_decisions(entries, report)
            text = json.dumps(report, indent=2, sort_keys=True) + "\n"
            if args.report:
                args.report.write_text(text)
            print(text, end="")
            return 0 if report["all_verified"] else 2
    except (ledger.LedgerError, ProbeError) as exc:
        print(f"override_postswitch: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
