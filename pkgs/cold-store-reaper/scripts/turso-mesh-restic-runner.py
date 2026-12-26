#!/usr/bin/env python3
"""Restic backup runner for the class-A and class-B Turso mesh legs.

The restic execution leg of the backup-mesh class-A Turso leg (design
``doc/2026-11-23T16-34-18Z_design_backup_mesh/note.md`` §5), built on
the slice-1 planner/manifest module ``turso-mesh-class-a.py``
(PR #13476). Code only: no live export, R2 write, or credential access
happens in this slice — the live backend is selected by configuration
and every external stage is an injectable command seam, so the whole
runner is testable against a local restic-repository fixture and a
fixture dump.

For each database in the selected class:

1. Export: run the export command seam for that database. The seam is
   a command template with ``{db}``, ``{dump}`` and ``{sqlite}``
   placeholders; it must write the filtered SQL dump (the
   export-turso.sh proven path, with its libsql /dump repair filter)
   to ``{dump}`` and the rebuilt SQLite file to ``{sqlite}``. In live
   configuration this wraps ``scripts/export-turso.sh``'s per-database
   output; in tests it is a fixture writer.
2. Manifest: build the export manifest with slice 1's
   ``build_manifest`` and write it next to the compressed dump.
3. Compress + snapshot: stream the dump through the compressor seam
   (default ``zstd``, the design's stream-zstd) into the staging
   directory — the dump is never loaded whole — then take ONE restic
   snapshot of the staging directory (compressed dump + manifest
   together, so restore verification always finds the manifest
   alongside the snapshot's dump), tagged ``class-a`` or ``class-b``,
   ``mesh=turso-mesh`` and ``db=<name>``, against the dedicated
   repository ``restic-turso-mesh`` (live: the R2 ``supabase-backups``
   bucket; the repository URL arrives by configuration only).

After successful databases, retention runs once for the selected class:
``restic forget --keep-daily 7 --keep-weekly 8 --keep-monthly 12
--prune`` (design §5).

Failure isolation: one database's failure is reported on its own
line, never blocks the others, and makes the run exit non-zero at the
end. The restic password arrives by environment-variable NAME
(``--password-env``, default ``RESTIC_PASSWORD``); the runner passes
the named variable's value to restic through the child process
environment (``RESTIC_PASSWORD``, the interface restic consumes) and
never stores, prints, or logs the value. The repository URL is
configuration, never hard-coded beyond the documented default
repository name.

Class A keeps its existing explicit/default invocation. Class B accepts
either ``--plan`` with the cohort planner's JSON output or ``--inventory``
with one runtime database name per line plus ``--date``. The resulting plan
is validated and only its listed due-cohort databases reach the exporter.

Usage:

    turso-mesh-restic-runner.py run [--db NAME ...] \
        --repo URL --export-cmd 'TEMPLATE' [--work DIR] \
        [--restic-bin PATH] [--compress-cmd 'zstd -q -c'] \
        [--no-retention] [--exported-at ISO-8601]
    turso-mesh-restic-runner.py run --plan due-cohort.json \
        --repo URL --export-cmd 'TEMPLATE' [--work DIR] ...
    turso db list | turso-mesh-restic-runner.py run --inventory - \
        --date YYYY-MM-DD --repo URL --export-cmd 'TEMPLATE' ...
"""

import argparse
import fcntl
import importlib.util
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
from datetime import date, datetime, timezone
from pathlib import Path

_HERE = Path(__file__).resolve().parent


def _load_class_a():
    spec = importlib.util.spec_from_file_location(
        "turso_mesh_class_a", _HERE / "turso-mesh-class-a.py"
    )
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


CLASS_A = _load_class_a()
CLASS_A_DATABASES = CLASS_A.CLASS_A_DATABASES


def _load_cohort_planner():
    spec = importlib.util.spec_from_file_location(
        "turso_mesh_cohorts", _HERE / "turso-mesh-cohorts.py"
    )
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


COHORT_PLANNER = _load_cohort_planner()
CLASS_A_NAMES = frozenset(CLASS_A_DATABASES)

DEFAULT_REPOSITORY_NAME = "restic-turso-mesh"
RETENTION = (("--keep-daily", "7"), ("--keep-weekly", "8"), ("--keep-monthly", "12"))
SNAPSHOT_CLASSES = frozenset({"a", "b"})


def _parse_class_b_date(day_text, label):
    """Parse one strict YYYY-MM-DD date used by the cohort planner."""
    try:
        day = date.fromisoformat(day_text) if isinstance(day_text, str) else None
    except ValueError:
        day = None
    if day is None or day.isoformat() != day_text:
        raise ValueError("%s must be YYYY-MM-DD" % label)
    return day


def validate_class_b_plan(plan):
    """Validate planner output before any file, subprocess, or network effect."""
    if not isinstance(plan, dict):
        raise ValueError("class-B cohort plan must be a JSON object")

    day_text = plan.get("date")
    day = _parse_class_b_date(day_text, "class-B cohort plan date")
    cohort = plan.get("cohort")
    if type(cohort) is not int or not 0 <= cohort < COHORT_PLANNER.COHORTS:
        raise ValueError(
            "class-B cohort plan cohort must be 0..%d" % (COHORT_PLANNER.COHORTS - 1)
        )
    expected = COHORT_PLANNER.cohort_for_date(day)
    if cohort != expected:
        raise ValueError(
            "class-B cohort plan cohort %d does not match date %s (expected %d)"
            % (cohort, day_text, expected)
        )

    databases = plan.get("databases")
    if not isinstance(databases, list):
        raise ValueError("class-B cohort plan databases must be a JSON array")
    seen = set()
    for name in databases:
        if (
            not isinstance(name, str)
            or not re.fullmatch(r"[A-Za-z0-9._-]+", name)
            or name in {".", ".."}
        ):
            raise ValueError("class-B cohort plan contains an invalid database name")
        if name in CLASS_A_NAMES:
            raise ValueError(
                "class-A database %s is not allowed in a class-B cohort plan" % name
            )
        if COHORT_PLANNER.cohort_of(name) != cohort:
            raise ValueError(
                "database %s is not assigned to due cohort %d" % (name, cohort)
            )
        if name in seen:
            raise ValueError("class-B cohort plan repeats database %s" % name)
        seen.add(name)

    excluded = plan.get("excluded_class_a", [])
    if not isinstance(excluded, list) or any(
        not isinstance(name, str) or name not in CLASS_A_NAMES for name in excluded
    ):
        raise ValueError(
            "class-B cohort plan excluded_class_a must list only class-A names"
        )
    return {
        "date": day_text,
        "cohort": cohort,
        "databases": list(databases),
        "excluded_class_a": list(excluded),
    }


def load_class_b_plan(path):
    """Read and validate the cohort planner output before any side effects."""
    try:
        with open(path, encoding="utf-8") as handle:
            plan = json.load(handle)
    except (OSError, ValueError) as exc:
        raise ValueError("cannot read class-B cohort plan %s: %s" % (path, exc))
    return validate_class_b_plan(plan)


def plan_class_b_from_inventory(lines, date_text):
    """Build the due plan from runtime inventory lines and validate it."""
    day = _parse_class_b_date(date_text, "--date")
    inventory = COHORT_PLANNER.read_inventory(lines)
    return validate_class_b_plan(COHORT_PLANNER.plan(inventory, day))


def _run(cmd, **kw):
    return subprocess.run(cmd, **kw)


def _run_with_stderr(cmd, **kw):
    """Forward child output to Python stderr without passing it as an fd.

    The class-B CLI captures its stdout as a JSON record, so subprocess
    progress must stay on stderr. Tests and embedders can redirect
    ``sys.stderr`` to a stream without ``fileno()``; capture child output
    first so those streams remain supported.
    """
    proc = subprocess.run(
        cmd,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        **kw,
    )
    if proc.stdout:
        sys.stderr.write(proc.stdout)
    return proc


def export_one(db, stage_dir, export_cmd):
    """Run the export seam for one database; returns (dump, sqlite)."""
    dump = stage_dir / ("%s.sql" % db)
    sqlite = stage_dir / ("%s.db" % db)
    template = (
        export_cmd.replace("{db}", db)
        .replace("{dump}", str(dump))
        .replace("{sqlite}", str(sqlite))
    )
    # Class-B mode writes one machine-readable JSON record to stdout. Keep
    # exporter progress on stderr so it cannot corrupt that record when the
    # daily wrapper captures runner stdout.
    proc = _run_with_stderr(shlex.split(template))
    if proc.returncode != 0:
        raise RuntimeError("export command failed (exit %d)" % proc.returncode)
    if not dump.is_file() or not sqlite.is_file():
        raise RuntimeError("export command did not produce dump and sqlite files")
    return dump, sqlite


def compress_dump(dump, out_path, compress_cmd):
    """Stream ``dump`` through the compressor seam into ``out_path``."""
    with open(dump, "rb") as src, open(out_path, "wb") as dst:
        proc = subprocess.run(shlex.split(compress_cmd), stdin=src, stdout=dst)
    if proc.returncode != 0:
        raise RuntimeError("compressor failed (exit %d)" % proc.returncode)


def restic_backup(db, stage_dir, repo, restic_bin, env_extra, snapshot_class):
    cmd = [
        restic_bin,
        "--repo",
        repo,
        "backup",
        str(stage_dir),
    ]
    for tag in (
        "class-%s" % snapshot_class,
        "mesh=turso-mesh",
        "db=%s" % db,
    ):
        cmd += ["--tag", tag]
    # Class-B mode writes one machine-readable JSON record to stdout. Keep
    # Restic's human progress output on stderr so it cannot corrupt that
    # record when the daily wrapper captures runner stdout.
    proc = _run_with_stderr(cmd, env=env_extra)
    if proc.returncode != 0:
        raise RuntimeError("restic backup failed (exit %d)" % proc.returncode)


def restic_retention(repo, restic_bin, env_extra, snapshot_class):
    cmd = [
        restic_bin,
        "--repo",
        repo,
        "forget",
        "--tag",
        "class-%s" % snapshot_class,
    ]
    for flag, value in RETENTION:
        cmd += [flag, value]
    cmd.append("--prune")
    proc = _run_with_stderr(cmd, env=env_extra)
    if proc.returncode != 0:
        raise RuntimeError("restic forget failed (exit %d)" % proc.returncode)


def run(
    databases,
    repo,
    export_cmd,
    work_dir,
    restic_bin="restic",
    compress_cmd="zstd -q -c",
    password_env="RESTIC_PASSWORD",
    exported_at=None,
    retention=True,
    snapshot_class="a",
    status_stream=None,
):
    """Back up each database independently; returns a per-db report.

    The report maps each database name to "ok" or the failure text.
    Retention runs only when at least one database succeeded.
    """
    if snapshot_class not in SNAPSHOT_CLASSES:
        raise ValueError("snapshot_class must be 'a' or 'b'")
    status_stream = status_stream or sys.stdout
    if password_env not in os.environ:
        # Named, never valued: say which variable is missing, nothing more.
        print(
            "turso-mesh-restic: WARNING: password env %s is not set; "
            "restic will fail unless the repository needs no password" % password_env,
            file=sys.stderr,
        )
    env = dict(os.environ)
    if password_env in os.environ:
        # Restic consumes the password from RESTIC_PASSWORD (or a
        # password file); it does not resolve an arbitrary variable
        # name by itself. Pass the named variable's value through the
        # child environment under the name restic reads. The value is
        # never printed, stored, or logged by this runner.
        env["RESTIC_PASSWORD"] = os.environ[password_env]
    exported_at = exported_at or datetime.now(timezone.utc).strftime(
        "%Y-%m-%dT%H:%M:%SZ"
    )
    work = Path(work_dir)
    work.mkdir(parents=True, exist_ok=True)
    report = {}
    for db in databases:
        # Restic retention groups snapshots by source path. Keep one
        # stable stage path per database across cycles, and lock it so a
        # concurrent manual/timer run cannot clear another run's input.
        lock_path = work.with_name(work.name + ".%s.lock" % db)
        lock_fd = os.open(lock_path, os.O_CREAT | os.O_RDWR, 0o600)
        try:
            try:
                fcntl.flock(lock_fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                raise RuntimeError("another mesh run holds the %s stage lock" % db)
            stage = work / db
            if stage.is_symlink():
                raise RuntimeError("refusing symlinked stage path for %s" % db)
            if stage.exists():
                shutil.rmtree(stage)
            stage.mkdir(mode=0o700)
            try:
                dump, sqlite = export_one(db, stage, export_cmd)
                manifest = CLASS_A.build_manifest_from_dump_file(
                    db, str(sqlite), str(dump), exported_at
                )
                (stage / "manifest.json").write_text(
                    json.dumps(manifest, indent=2, sort_keys=True) + "\n",
                    encoding="utf-8",
                )
                compress_dump(dump, stage / ("%s.sql.zst" % db), compress_cmd)
                dump.unlink()
                sqlite.unlink()
                restic_backup(db, stage, repo, restic_bin, env, snapshot_class)
            finally:
                if stage.exists() and not stage.is_symlink():
                    shutil.rmtree(stage)
            report[db] = "ok"
            print("turso-mesh-restic: %s: snapshot filed" % db, file=status_stream)
        except Exception as exc:  # per-db isolation is the contract
            report[db] = "failed: %s" % exc
            print("turso-mesh-restic: %s: ERROR: %s" % (db, exc), file=sys.stderr)
        finally:
            os.close(lock_fd)
    if retention and any(v == "ok" for v in report.values()):
        try:
            restic_retention(repo, restic_bin, env, snapshot_class)
        except Exception as exc:
            report["__retention__"] = "failed: %s" % exc
            print("turso-mesh-restic: retention: ERROR: %s" % exc, file=sys.stderr)
    return report


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Run class-A or due class-B Turso mesh Restic backups.",
        allow_abbrev=False,
    )
    sub = parser.add_subparsers(dest="command", required=True)
    run_p = sub.add_parser(
        "run",
        help="back up class-A databases or a due class-B cohort",
        allow_abbrev=False,
    )
    run_p.add_argument(
        "--db",
        action="append",
        default=[],
        help="class-A database to back up (repeatable; default: class-A three)",
    )
    input_mode = run_p.add_mutually_exclusive_group()
    input_mode.add_argument(
        "--plan",
        metavar="FILE",
        help="cohort planner JSON; selects class-B mode and only its due databases",
    )
    input_mode.add_argument(
        "--inventory",
        metavar="FILE|-",
        help="runtime database names, one per line; use - to read stdin",
    )
    run_p.add_argument(
        "--date",
        metavar="YYYY-MM-DD",
        help="due cohort date; required with --inventory",
    )
    run_p.add_argument(
        "--repo",
        required=True,
        help="restic repository URL (live: R2 supabase-backups/%s)"
        % DEFAULT_REPOSITORY_NAME,
    )
    run_p.add_argument(
        "--export-cmd",
        required=True,
        help="export seam template with {db} {dump} {sqlite}",
    )
    run_p.add_argument("--work", default=None, help="staging work directory")
    run_p.add_argument("--restic-bin", default="restic")
    run_p.add_argument("--compress-cmd", default="zstd -q -c")
    run_p.add_argument(
        "--password-env",
        default="RESTIC_PASSWORD",
        help="NAME of the env var holding the restic password",
    )
    run_p.add_argument("--exported-at", default=None)
    run_p.add_argument("--no-retention", action="store_true")
    args = parser.parse_args(argv)
    if (args.plan or args.inventory) and args.db:
        print(
            "turso-mesh-restic: --db cannot be combined with class-B input",
            file=sys.stderr,
        )
        return 2
    if args.inventory and not args.date:
        print("turso-mesh-restic: --inventory requires --date", file=sys.stderr)
        return 2
    if args.date and not args.inventory:
        print("turso-mesh-restic: --date requires --inventory", file=sys.stderr)
        return 2
    plan = None
    if args.plan:
        try:
            plan = load_class_b_plan(args.plan)
        except ValueError as exc:
            print("turso-mesh-restic: invalid class-B plan: %s" % exc, file=sys.stderr)
            return 2
    elif args.inventory:
        try:
            if args.inventory == "-":
                plan = plan_class_b_from_inventory(sys.stdin, args.date)
            else:
                with open(args.inventory, encoding="utf-8") as handle:
                    plan = plan_class_b_from_inventory(handle, args.date)
        except (OSError, ValueError) as exc:
            print(
                "turso-mesh-restic: invalid class-B inventory: %s" % exc,
                file=sys.stderr,
            )
            return 2
    exported_at = args.exported_at or datetime.now(timezone.utc).strftime(
        "%Y-%m-%dT%H:%M:%SZ"
    )
    work = args.work or os.environ.get(
        "TURSO_MESH_RESTIC_WORK_DIR",
        str(Path(os.environ.get("TMPDIR", "/tmp")) / "turso-mesh-restic"),
    )
    outcomes = run(
        plan["databases"] if plan else args.db or list(CLASS_A_DATABASES),
        args.repo,
        args.export_cmd,
        work,
        restic_bin=args.restic_bin,
        compress_cmd=args.compress_cmd,
        password_env=args.password_env,
        exported_at=exported_at,
        retention=not args.no_retention,
        snapshot_class="b" if plan else "a",
        status_stream=sys.stderr if plan else sys.stdout,
    )
    if plan:
        record = {
            "date": plan["date"],
            "cohort": plan["cohort"],
            "generated_at": exported_at,
            "class": "B",
            "databases": plan["databases"],
            "excluded_class_a": plan["excluded_class_a"],
            "ok": not any(value != "ok" for value in outcomes.values()),
            "outcomes": outcomes,
        }
    else:
        record = outcomes
    failed = [key for key, value in outcomes.items() if value != "ok"]
    print(json.dumps(record, indent=2, sort_keys=True))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
