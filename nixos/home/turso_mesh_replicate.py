#!/usr/bin/env python3
"""One-shot copy of the R2 mesh snapshot set to the laptop repository.

Command line: no positional arguments or options; only ``--help`` is accepted.
Repository names and the shared Restic password are supplied through the
runtime environment. No repository maintenance or scheduling is performed.
"""

import argparse
import sys


class ReplicationError(Exception):
    pass


def parse_arguments(argv):
    parser = argparse.ArgumentParser(
        description="Copy all R2 mesh snapshots to the laptop Restic repository."
    )
    parser.allow_abbrev = False
    return parser.parse_args(argv)


def main(argv=None, environ=None, runner=None, out=sys.stdout, err=sys.stderr):
    parse_arguments(sys.argv[1:] if argv is None else argv)
    print("turso-mesh-replicate: FAILED copy command is not implemented", file=err)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
