#!/usr/bin/env python3
"""Restore class-A mesh snapshots and record watchdog evidence (#13463).

Command line contract: ``run --store {r2,laptop,drive} --repo URL
--record-dir PATH`` is the complete interface; only ``--scratch-parent``,
binary paths, and ``--password-env`` are optional. Unknown or partial
arguments fail before any subprocess, network access, or file write. The selected repository is
read-only; restores and SQLite rebuilds happen only under a temporary
scratch directory. The receipt is written after all three database
manifests match, or as a failed record naming the database that did not.
"""

import argparse
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
from datetime import datetime, timezone
from pathlib import Path

_HERE = Path(__file__).resolve().parent
_SPEC = importlib.util.spec_from_file_location(
    "turso_mesh_class_a", _HERE / "turso-mesh-class-a.py"
)
CLASS_A = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(CLASS_A)
CLASS_A_DATABASES = CLASS_A.CLASS_A_DATABASES
STORES = ("r2", "laptop", "drive")
LEG = "class-a"
SNAPSHOT_TAGS = ("class-a", "mesh=turso-mesh")


class VerificationError(Exception):
    pass


def _restic_env(env, password_env):
    if password_env not in env:
        raise VerificationError(
            f"required password environment variable {password_env} is missing"
        )
    child = dict(env)
    child["RESTIC_PASSWORD"] = env[password_env]
    return child


def _latest_snapshot(db, repo, restic_bin, child_env, runner):
    cmd = [restic_bin, "--repo", repo, "snapshots", "--json", "--latest", "1"]
    # Restic ORs repeated --tag filters; one comma-separated group is AND.
    cmd += ["--tag", ",".join(SNAPSHOT_TAGS + (f"db={db}",))]
    result = runner(cmd, capture_output=True, text=True, env=child_env, check=False)
    if result.returncode != 0:
        raise VerificationError(
            f"database {db}: restic snapshots failed (exit {result.returncode})"
        )
    try:
        snapshots = json.loads(result.stdout)
    except (TypeError, json.JSONDecodeError) as exc:
        raise VerificationError(
            f"database {db}: restic returned invalid snapshot JSON"
        ) from exc
    if not isinstance(snapshots, list) or not snapshots:
        raise VerificationError(f"database {db}: no class-a snapshot is available")

    candidates = []
    for snapshot in snapshots:
        if (
            not isinstance(snapshot, dict)
            or not isinstance(snapshot.get("id"), str)
            or not snapshot["id"]
            or not isinstance(snapshot.get("hostname"), str)
            or not isinstance(snapshot.get("paths"), list)
            or any(not isinstance(path, str) for path in snapshot["paths"])
            or not isinstance(snapshot.get("time"), str)
        ):
            raise VerificationError(
                f"database {db}: restic returned a malformed snapshot record"
            )
        try:
            timestamp = datetime.fromisoformat(snapshot["time"].replace("Z", "+00:00"))
        except ValueError as exc:
            raise VerificationError(
                f"database {db}: snapshot {snapshot['id']} has an invalid timestamp"
            ) from exc
        if timestamp.utcoffset() is None:
            raise VerificationError(
                f"database {db}: snapshot {snapshot['id']} timestamp has no timezone"
            )
        try:
            timestamp_utc = timestamp.astimezone(timezone.utc)
        except (OverflowError, ValueError) as exc:
            raise VerificationError(
                f"database {db}: snapshot {snapshot['id']} timestamp is out of range"
            ) from exc
        candidates.append((timestamp_utc, snapshot["id"]))

    # Restic --latest is per host/path. Break equal-time ties by ID so array
    # ordering never changes which snapshot the verifier selects.
    return max(candidates)[1]


def _restore_one(
    db, repo, scratch, restic_bin, zstd_bin, sqlite3_bin, child_env, runner
):
    snapshot_id = _latest_snapshot(db, repo, restic_bin, child_env, runner)
    target = scratch / f"restore-{db}"
    restored = runner(
        [
            restic_bin,
            "--repo",
            repo,
            "restore",
            snapshot_id,
            "--target",
            str(target),
            "--verify",
        ],
        capture_output=True,
        text=True,
        env=child_env,
        check=False,
    )
    if restored.returncode != 0:
        raise VerificationError(
            f"database {db}: restic restore --verify failed (exit {restored.returncode})"
        )

    dumps = list(target.rglob(f"{db}.sql.zst"))
    if len(dumps) != 1:
        raise VerificationError(
            f"database {db}: expected one restored {db}.sql.zst, found {len(dumps)}"
        )
    dump_zst = dumps[0]
    manifest_path = dump_zst.parent / "manifest.json"
    if not manifest_path.is_file():
        raise VerificationError(
            f"database {db}: restored snapshot has no manifest.json"
        )
    try:
        expected = json.loads(manifest_path.read_text(encoding="utf-8"))
        if not isinstance(expected, dict):
            raise ValueError("manifest must be a JSON object")
        exported_at = expected["exported_at"]
        tables = expected["tables"]
        if (
            expected.get("database") != db
            or not isinstance(exported_at, str)
            or not isinstance(tables, list)
            or any(
                not isinstance(table, dict)
                or not isinstance(table.get("name"), str)
                or not isinstance(table.get("sha256"), str)
                for table in tables
            )
        ):
            raise ValueError(
                "manifest identifies another database or has no export time"
            )
        table_names = set()
        for table in tables:
            name = table["name"]
            # JSON booleans are Python ints, and True == 1. Reject them before
            # comparing evidence so a malformed manifest cannot verify as ok.
            rows = table.get("rows")
            if type(rows) is not int or rows < 0:
                raise ValueError(
                    f"table {name} row count must be a nonnegative integer"
                )
            if name in table_names:
                raise ValueError(f"duplicate table entry {name}")
            table_names.add(name)
    except (OSError, ValueError, KeyError, json.JSONDecodeError) as exc:
        raise VerificationError(
            f"database {db}: restored manifest is unreadable ({exc})"
        ) from exc

    dump = scratch / f"{db}.sql"
    with dump_zst.open("rb") as src, dump.open("wb") as dst:
        decompressed = runner(
            [zstd_bin, "--decompress", "--stdout"],
            stdin=src,
            stdout=dst,
            stderr=subprocess.PIPE,
            env={
                key: value
                for key, value in child_env.items()
                if key != "RESTIC_PASSWORD"
            },
            check=False,
        )
    if decompressed.returncode != 0:
        raise VerificationError(
            f"database {db}: zstd decompression failed (exit {decompressed.returncode})"
        )

    sqlite_path = scratch / f"{db}.sqlite"
    with dump.open("rb") as sql:
        rebuilt = runner(
            [sqlite3_bin, str(sqlite_path)],
            stdin=sql,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
            env={
                key: value
                for key, value in child_env.items()
                if key != "RESTIC_PASSWORD"
            },
            check=False,
        )
    if rebuilt.returncode != 0:
        raise VerificationError(
            f"database {db}: SQLite rebuild failed (exit {rebuilt.returncode})"
        )
    try:
        actual = CLASS_A.build_manifest_from_dump_file(
            db, str(sqlite_path), str(dump), exported_at
        )
    except Exception as exc:
        raise VerificationError(
            f"database {db}: manifest rebuild failed ({type(exc).__name__})"
        ) from exc
    if actual["dump_sha256"] != expected.get("dump_sha256"):
        raise VerificationError(f"database {db}: restored dump SHA-256 mismatch")
    expected_tables = {table["name"]: table for table in expected.get("tables", [])}
    actual_tables = {table["name"]: table for table in actual["tables"]}
    if expected_tables.keys() != actual_tables.keys():
        raise VerificationError(
            f"database {db}: restored table set does not match the manifest"
        )
    for table in sorted(expected_tables):
        old = expected_tables[table]
        new = actual_tables[table]
        if old.get("rows") != new.get("rows"):
            raise VerificationError(
                f"database {db}: table {table} row-count mismatch expected={old.get('rows')} actual={new.get('rows')}"
            )
        if old.get("sha256") != new.get("sha256"):
            raise VerificationError(
                f"database {db}: table {table} content hash mismatch"
            )
    return snapshot_id


def _write_receipt(record_dir, receipt):
    record_dir.mkdir(parents=True, exist_ok=True)
    destination = record_dir / f"{LEG}.{receipt['store']}.json"
    fd, temporary = tempfile.mkstemp(
        prefix=f".{destination.name}.", suffix=".tmp", dir=record_dir
    )
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as stream:
            json.dump(receipt, stream, indent=2, sort_keys=True)
            stream.write("\n")
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(temporary, destination)
        directory_fd = os.open(record_dir, os.O_RDONLY)
        try:
            os.fsync(directory_fd)
        finally:
            os.close(directory_fd)
    finally:
        if os.path.exists(temporary):
            os.unlink(temporary)


def run_verify(
    *,
    store,
    repo,
    record_dir,
    scratch_parent=None,
    env=None,
    restic_bin="restic",
    zstd_bin="zstd",
    sqlite3_bin="sqlite3",
    password_env="RESTIC_PASSWORD",
    runner=subprocess.run,
    now=None,
):
    """Verify every class-A DB from one store; return ``(exit, receipt)``.

    The export manifest is the oracle: the restored dump SHA-256 and
    every table's row count and content hash must match it exactly.
    """
    if store not in STORES:
        raise VerificationError(f"store must be one of {', '.join(STORES)}")
    if not isinstance(repo, str) or not repo.strip():
        raise VerificationError("repository URL must be non-empty")
    environment = os.environ if env is None else env
    record_dir = Path(record_dir)
    scratch_root = Path(scratch_parent) if scratch_parent else None
    verified_at = now or datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    snapshots = {}
    result = "ok"
    detail = "all three database dumps and table manifests match"
    try:
        # Credential failure is a failed attempt, not permission to retain an
        # earlier success receipt. Validate before scratch or subprocess work.
        child_env = _restic_env(environment, password_env)
        if scratch_root is not None:
            scratch_root.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(
            prefix="turso-mesh-restore-verify-", dir=scratch_root
        ) as temp:
            scratch = Path(temp)
            for db in CLASS_A_DATABASES:
                try:
                    snapshots[db] = _restore_one(
                        db,
                        repo,
                        scratch,
                        restic_bin,
                        zstd_bin,
                        sqlite3_bin,
                        child_env,
                        runner,
                    )
                except VerificationError as exc:
                    raise VerificationError(str(exc)) from exc
    except (OSError, VerificationError) as exc:
        result = "failed"
        detail = str(exc)

    receipt = {
        "leg": LEG,
        "store": store,
        "verified_at": verified_at,
        "result": result,
        "detail": detail,
        "snapshots": snapshots,
    }
    _write_receipt(record_dir, receipt)
    return (0 if result == "ok" else 1), receipt


def parse_arguments(argv):
    parser = argparse.ArgumentParser(
        description="Verify class-A restic restores and write a mesh watchdog receipt."
    )
    parser.allow_abbrev = False
    sub = parser.add_subparsers(dest="command", required=True)
    run = sub.add_parser("run", help="verify every class-A database in one mesh store")
    run.add_argument("--store", required=True, choices=STORES)
    run.add_argument("--repo", required=True)
    run.add_argument("--record-dir", required=True)
    run.add_argument("--scratch-parent", default=None)
    run.add_argument("--restic-bin", default="restic")
    run.add_argument("--zstd-bin", default="zstd")
    run.add_argument("--sqlite3-bin", default="sqlite3")
    run.add_argument(
        "--password-env",
        default="RESTIC_PASSWORD",
        help="environment variable NAME for the restic password",
    )
    return parser, run


def main(argv=None):
    parser, _run_parser = parse_arguments(sys.argv[1:] if argv is None else argv)
    args = parser.parse_args(sys.argv[1:] if argv is None else argv)
    if args.command != "run":
        parser.error("a command is required")
    for binary in (args.restic_bin, args.zstd_bin, args.sqlite3_bin):
        if shutil.which(binary) is None:
            print(
                f"turso-mesh-restore-verify: required command not found: {binary}",
                file=sys.stderr,
            )
            return 2
    try:
        code, receipt = run_verify(
            store=args.store,
            repo=args.repo,
            record_dir=args.record_dir,
            scratch_parent=args.scratch_parent,
            restic_bin=args.restic_bin,
            zstd_bin=args.zstd_bin,
            sqlite3_bin=args.sqlite3_bin,
            password_env=args.password_env,
        )
    except VerificationError as exc:
        print(f"turso-mesh-restore-verify: FAILED {exc}", file=sys.stderr)
        return 2
    print(json.dumps(receipt, sort_keys=True))
    return code


if __name__ == "__main__":
    raise SystemExit(main())
