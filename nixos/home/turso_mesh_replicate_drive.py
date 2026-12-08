#!/usr/bin/env python3
"""One-shot copy of the R2 mesh snapshot set to the Drive repository.

Command line: no positional arguments or options; only ``--help`` is accepted.
Repository names and the shared Restic password are supplied through the
runtime environment. No repository maintenance or scheduling is performed.
"""

import argparse
import importlib.util
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path


class ReplicationDriveError(Exception):
    pass


def parse_arguments(argv):
    parser = argparse.ArgumentParser(
        description="Copy all R2 mesh snapshots to the Drive Restic repository."
    )
    parser.allow_abbrev = False
    return parser.parse_args(argv)


def repositories_from_environment(environ):
    source = environ.get("TURSO_MESH_R2_REPOSITORY") or environ.get(
        "TURSO_MESH_RESTIC_REPOSITORY", ""
    )
    target = environ.get("TURSO_MESH_DRIVE_REPOSITORY", "")
    if not source:
        raise ReplicationDriveError(
            "required environment variable TURSO_MESH_R2_REPOSITORY "
            "or TURSO_MESH_RESTIC_REPOSITORY is empty"
        )
    if not target:
        raise ReplicationDriveError(
            "required environment variable TURSO_MESH_DRIVE_REPOSITORY is empty"
        )
    if source == target:
        raise ReplicationDriveError("R2 and Drive repositories must be distinct")
    laptop = environ.get("TURSO_MESH_LAPTOP_REPOSITORY", "")
    if laptop and laptop == target:
        raise ReplicationDriveError("Drive and laptop repositories must be distinct")

    password_variable = environ.get("TURSO_MESH_RESTIC_PASSWORD_ENV", "RESTIC_PASSWORD")
    if not password_variable:
        raise ReplicationDriveError(
            "required environment variable TURSO_MESH_RESTIC_PASSWORD_ENV is empty"
        )
    password = environ.get(password_variable, "")
    if not password:
        raise ReplicationDriveError(
            f"required environment variable {password_variable} is empty"
        )

    child_environment = dict(environ)
    child_environment["RESTIC_PASSWORD"] = password
    child_environment["RESTIC_FROM_PASSWORD"] = password
    return source, target, child_environment


def snapshot_lineage_reader():
    """Load the verifier's Restic source-lineage listing helper."""
    path = Path(__file__).with_name("turso_mesh_verify_snapshots.py")
    spec = importlib.util.spec_from_file_location("turso_mesh_verify_snapshots", path)
    if spec is None or spec.loader is None:
        raise ReplicationDriveError("existing mesh snapshot verifier is unavailable")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module._snapshot_lineage_ids, module.VerificationError


def replicate(restic, source, target, runner, child_environment, out):
    snapshot_lineage_ids, verification_error = snapshot_lineage_reader()

    def run_restic(argv, **kwargs):
        return runner(argv, env=child_environment, **kwargs)

    try:
        source_before = snapshot_lineage_ids(restic, "r2", source, run_restic)
    except verification_error as exc:
        raise ReplicationDriveError(
            f"r2: could not read source snapshot set ({exc})"
        ) from exc

    copied = runner(
        [restic, "copy", "--from-repo", source, "--repo", target],
        env=child_environment,
        capture_output=True,
        text=True,
        check=False,
    )
    if copied.returncode != 0:
        raise ReplicationDriveError(
            f"drive: restic copy failed (exit {copied.returncode}); R2 remains source"
        )

    try:
        source_after = snapshot_lineage_ids(restic, "r2", source, run_restic)
    except verification_error as exc:
        raise ReplicationDriveError(
            f"r2: could not re-read source snapshot set ({exc})"
        ) from exc

    try:
        drive_after = snapshot_lineage_ids(restic, "drive", target, run_restic)
    except verification_error as exc:
        raise ReplicationDriveError(
            f"drive: could not verify copied snapshot set ({exc})"
        ) from exc

    if source_after != source_before:
        raise ReplicationDriveError(
            "r2: source snapshot set changed during copy; retry"
        )

    missing = sorted(source_after - drive_after)
    extra = sorted(drive_after - source_after)
    if missing or extra:
        details = []
        if missing:
            details.append(f"missing snapshot lineage IDs {missing}")
        if extra:
            details.append(f"extra snapshot lineage IDs {extra}")
        raise ReplicationDriveError(
            f"drive: snapshot set diverged ({'; '.join(details)})"
        )

    print(
        json.dumps(
            {
                "status": "copied",
                "source": "r2",
                "target": "drive",
                "snapshots": len(source_after),
            },
            sort_keys=True,
        ),
        file=out,
    )
    return 0


def main(argv=None, environ=None, runner=None, out=sys.stdout, err=sys.stderr):
    parse_arguments(sys.argv[1:] if argv is None else argv)
    environment = os.environ if environ is None else environ
    try:
        source, target, child_environment = repositories_from_environment(environment)
        restic = shutil.which("restic", path=environment.get("PATH"))
        if not restic:
            raise ReplicationDriveError("restic is not available on PATH")
        if runner is None:
            runner = subprocess.run
        # Restic copy reads the source through RESTIC_FROM_PASSWORD and writes
        # the destination through RESTIC_PASSWORD; both use the named secret.
        return replicate(restic, source, target, runner, child_environment, out)
    except ReplicationDriveError as exc:
        print(f"turso-mesh-replicate-drive: FAILED {exc}", file=err)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
