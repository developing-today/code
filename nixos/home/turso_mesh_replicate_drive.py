#!/usr/bin/env python3
"""One-shot copy of the R2 mesh snapshot set to the Drive repository.

Command line: no positional arguments or options; only ``--help`` is accepted.
Repository names and the shared Restic password are supplied through the
runtime environment. No repository maintenance or scheduling is performed.
"""

import argparse
import os
import shutil
import subprocess
import sys


class ReplicationDriveError(Exception):
    pass


def parse_arguments(argv):
    parser = argparse.ArgumentParser(
        description="Copy all R2 mesh snapshots to the Drive Restic repository."
    )
    parser.allow_abbrev = False
    return parser.parse_args(argv)


def main(argv=None, environ=None, runner=None, out=sys.stdout, err=sys.stderr):
    parse_arguments(sys.argv[1:] if argv is None else argv)
    environment = os.environ if environ is None else environ
    try:
        source = environment.get("TURSO_MESH_R2_REPOSITORY") or environment.get(
            "TURSO_MESH_RESTIC_REPOSITORY", ""
        )
        target = environment.get("TURSO_MESH_DRIVE_REPOSITORY", "")
        if not source:
            raise ReplicationDriveError("required environment variable TURSO_MESH_R2_REPOSITORY or TURSO_MESH_RESTIC_REPOSITORY is empty")
        if not target:
            raise ReplicationDriveError("required environment variable TURSO_MESH_DRIVE_REPOSITORY is empty")
        if source == target:
            raise ReplicationDriveError("R2 and Drive repositories must be distinct")
        password_variable = environment.get("TURSO_MESH_RESTIC_PASSWORD_ENV", "RESTIC_PASSWORD")
        password = environment.get(password_variable, "")
        if not password:
            raise ReplicationDriveError(f"required environment variable {password_variable} is empty")
        restic = shutil.which("restic", path=environment.get("PATH"))
        if not restic:
            raise ReplicationDriveError("restic is not available on PATH")
        if runner is None:
            runner = subprocess.run
        raise ReplicationDriveError("Drive replication is not implemented")
    except ReplicationDriveError as exc:
        print(f"turso-mesh-replicate-drive: FAILED {exc}", file=err)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
