#!/usr/bin/env python3
"""Upload and verify Drive bundles for the four critical Fleet mirrors.

Command line: [--base DRIVE/PATH] [--root PATH]. Arguments are parsed
before reading the plan or starting an upload. A failing repository
does not prevent later repositories from being attempted; the run exits
non-zero if any fail.
"""

import argparse
import os
import sys

import bundle_drive
from ghb_common import backup_root, load_plan


DEFAULT_BASE = "R2 Migration (2026-12-21)/supabase-backups"
FLEET_REPOS = (
    "developing-today/code",
    "developing-today/fleet",
    "developing-today-forks/openchamber",
    "developing-today-forks/opencode",
)


def run_all(root, base):
    plan, problems = load_plan(root)
    if problems or not plan:
        for problem in problems:
            print(f"github-backup: {problem}", file=sys.stderr)
        if not plan and not problems:
            print("github-backup: backup plan is empty", file=sys.stderr)
        return 1

    planned = {item["repo"] for item in plan}
    missing = [repo for repo in FLEET_REPOS if repo not in planned]
    if missing:
        print(
            "github-backup: fleet repos missing from backup plan: "
            + ", ".join(missing),
            file=sys.stderr,
        )
        return 1

    failed = False
    for repo in FLEET_REPOS:
        try:
            result = bundle_drive.upload_repo(repo, root, base)
        except (OSError, RuntimeError, ValueError) as exc:
            print(f"github-backup: {repo}: FAILED: {exc}", file=sys.stderr)
            failed = True
            continue
        print(f"github-backup: {repo}: verified Drive bundle ({result['head']})")
    return 1 if failed else 0


def _parser():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument(
        "--base",
        default=DEFAULT_BASE,
        help="Drive folder path the bundles land under",
    )
    parser.add_argument(
        "--root", help="backup tree root (defaults to configured backup_root)"
    )
    return parser


def main(argv=None):
    args = _parser().parse_args(argv)
    root = (
        os.path.abspath(os.path.expanduser(args.root)) if args.root else backup_root()
    )
    return run_all(root, args.base)


if __name__ == "__main__":
    raise SystemExit(main())
