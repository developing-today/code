#!/usr/bin/env python3
"""Keep per-database class-B snapshot success timestamps across cohorts.

Command line contract: ``update --run-record FILE --inventory FILE|- --state
FILE`` is the complete interface. The command validates the full invocation
before reading inputs or writing state. The inventory is the current complete
Turso database list; class-A databases are excluded. Failed cohort outcomes
preserve the prior last-success timestamp.
"""

import argparse
import json
import os
import re
import sys
import tempfile
from datetime import datetime
from pathlib import Path

CLASS_A_DATABASES = {"atlas", "fleet-platform", "fleet-queue"}
DATABASE_NAME = re.compile(r"[A-Za-z0-9._-]+\Z")


class FreshnessError(ValueError):
    pass


def _timestamp(value, label):
    if not isinstance(value, str):
        raise FreshnessError(f"{label} must be a UTC timestamp")
    try:
        parsed = datetime.strptime(value, "%Y-%m-%dT%H:%M:%SZ")
    except ValueError as exc:
        raise FreshnessError(f"{label} must be a UTC timestamp") from exc
    if parsed.strftime("%Y-%m-%dT%H:%M:%SZ") != value:
        raise FreshnessError(f"{label} must be a canonical UTC timestamp")
    return value


def _inventory_names(lines):
    names = []
    seen = set()
    for raw in lines:
        name = raw.strip()
        if not name:
            continue
        if not DATABASE_NAME.fullmatch(name) or name in {".", ".."}:
            raise FreshnessError(f"invalid Turso database name {name!r}")
        if name in seen:
            raise FreshnessError(f"duplicate Turso database name {name}")
        seen.add(name)
        if name not in CLASS_A_DATABASES:
            names.append(name)
    if not names:
        raise FreshnessError("class-B database inventory is empty")
    return sorted(names)


def _validate_run_record(record, inventory, previous):
    if not isinstance(record, dict) or record.get("class") != "B":
        raise FreshnessError("run record must identify class B")
    generated_at = _timestamp(record.get("generated_at"), "run generated_at")
    databases = record.get("databases")
    outcomes = record.get("outcomes")
    if (
        not isinstance(databases, list)
        or not all(isinstance(name, str) for name in databases)
        or len(databases) != len(set(databases))
        or not isinstance(outcomes, dict)
        or not set(databases).issubset(outcomes)
        or set(outcomes) - set(databases) - {"__retention__"}
        or not set(databases).issubset(inventory)
        or not all(isinstance(value, str) for value in outcomes.values())
        or not isinstance(record.get("cohort"), int)
        or isinstance(record.get("cohort"), bool)
        or not 0 <= record["cohort"] < 14
        or not isinstance(record.get("ok"), bool)
        or record["ok"] != all(value == "ok" for value in outcomes.values())
    ):
        raise FreshnessError("invalid class-B run-record fields")

    prior_databases = {}
    if previous is not None:
        if not isinstance(previous, dict) or previous.get("class") != "B":
            raise FreshnessError("existing class-B freshness record is invalid")
        _timestamp(previous.get("updated_at"), "existing freshness updated_at")
        old = previous.get("databases")
        if not isinstance(old, dict):
            raise FreshnessError("existing class-B freshness databases are invalid")
        for name, entry in old.items():
            if (
                not isinstance(name, str)
                or not DATABASE_NAME.fullmatch(name)
                or not isinstance(entry, dict)
                or set(entry) != {"last_success_at"}
            ):
                raise FreshnessError("existing class-B freshness entry is invalid")
            stamp = entry["last_success_at"]
            if stamp is not None:
                _timestamp(stamp, f"last_success_at for {name}")
            prior_databases[name] = stamp

    entries = {}
    for name in inventory:
        last_success = prior_databases.get(name)
        if outcomes.get(name) == "ok":
            last_success = generated_at
        entries[name] = {"last_success_at": last_success}
    return {
        "class": "B",
        "updated_at": generated_at,
        "databases": entries,
    }


def update_state(inventory_lines, run_record, previous=None):
    inventory = _inventory_names(inventory_lines)
    return _validate_run_record(run_record, inventory, previous)


def _read_json(path, label):
    try:
        with open(path, encoding="utf-8") as stream:
            return json.load(stream)
    except (OSError, json.JSONDecodeError) as exc:
        raise FreshnessError(f"cannot read {label}: {exc}") from exc


def _write_atomic(path, state):
    destination = Path(path)
    destination.parent.mkdir(parents=True, exist_ok=True)
    fd, temporary = tempfile.mkstemp(
        prefix=f".{destination.name}.", suffix=".tmp", dir=destination.parent
    )
    try:
        os.fchmod(fd, 0o600)
        with os.fdopen(fd, "w", encoding="utf-8") as stream:
            json.dump(state, stream, indent=2, sort_keys=True)
            stream.write("\n")
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(temporary, destination)
        directory_fd = os.open(destination.parent, os.O_RDONLY)
        try:
            os.fsync(directory_fd)
        finally:
            os.close(directory_fd)
    finally:
        if os.path.exists(temporary):
            os.unlink(temporary)


def main(argv=None, stdin=None, out=sys.stdout, err=sys.stderr):
    parser = argparse.ArgumentParser(
        description="Update class-B per-database snapshot freshness evidence.",
        allow_abbrev=False,
    )
    subparsers = parser.add_subparsers(dest="command", required=True)
    update = subparsers.add_parser("update", allow_abbrev=False)
    update.add_argument("--run-record", required=True)
    update.add_argument("--inventory", required=True, help="file path or - for stdin")
    update.add_argument("--state", required=True)
    args = parser.parse_args(sys.argv[1:] if argv is None else argv)

    try:
        if not args.run_record or not args.inventory or not args.state:
            raise FreshnessError(
                "run-record, inventory, and state paths must be non-empty"
            )
        state_path = Path(args.state).resolve()
        input_paths = {Path(args.run_record).resolve()}
        if args.inventory != "-":
            input_paths.add(Path(args.inventory).resolve())
        if state_path in input_paths:
            raise FreshnessError("state path must be distinct from every input path")
        run_record = _read_json(args.run_record, "class-B run record")
        previous = None
        if os.path.exists(args.state):
            previous = _read_json(args.state, "class-B freshness record")
        inventory_stream = stdin if stdin is not None else sys.stdin
        if args.inventory == "-":
            names = inventory_stream.readlines()
        else:
            try:
                with open(args.inventory, encoding="utf-8") as stream:
                    names = stream.readlines()
            except OSError as exc:
                raise FreshnessError(f"cannot read Turso inventory: {exc}") from exc
        state = update_state(names, run_record, previous)
        _write_atomic(args.state, state)
    except (FreshnessError, OSError) as exc:
        print(f"turso-mesh-class-b-freshness: FAILED {exc}", file=err)
        return 1
    json.dump(state, out, indent=2, sort_keys=True)
    out.write("\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
