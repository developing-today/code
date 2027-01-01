#!/usr/bin/env python3
"""Publish every fleet repo's mirror to the Cloudflare rehost bucket.

Operator CLI contract (#3352): all flags are parsed strictly before reading
the plan or starting a publish; unknown, abbreviated, or unexpected arguments
exit with code 2.

Command line:
    [--bucket NAME] [--root PATH] [--force-overwrite-live-sync]

By default, daily `github-hosted-daily` runs preserve fresh live
`github-hosted-sync` generations (within 24 hours OR already at the same HEAD
OID) so the daily safety net never clobbers live `refs/pull/*`, `pulls.json`,
or incremental delta chains. Pass `--force-overwrite-live-sync` to force
daily overwrite. A failing repository does not prevent later repositories
from being attempted; the run exits non-zero if any fail (same contract as
bundle_r2_all).
"""

import argparse
from datetime import datetime, timezone
import json
import os
import shutil
import sys
import tempfile

import rehost_publish
from ghb_common import backup_root, load_plan, mirror_path, valid_mirror
from plain_mirror import FLEET_REPOS

LIVE_SYNC_PRESERVE_MAX_AGE_SECONDS = 86400
PRESERVED_SYNC_FILENAME = "rehost-preserved-sync.json"


def _parse_iso_utc(raw):
    if not isinstance(raw, str) or not raw.strip():
        return None
    try:
        parsed = datetime.fromisoformat(raw.strip().replace("Z", "+00:00"))
    except ValueError:
        return None
    if parsed.tzinfo is None:
        return parsed.replace(tzinfo=timezone.utc)
    return parsed.astimezone(timezone.utc)


def should_preserve_live_sync(
    previous_doc,
    local_head,
    *,
    now_dt=None,
    max_age_seconds=LIVE_SYNC_PRESERVE_MAX_AGE_SECONDS,
):
    """Return True when daily publisher must preserve an existing live sync generation.

    Preserves `github-hosted-sync` whenever it is either already at `local_head`
    or younger than `max_age_seconds` (default 24h), so daily publishes act as a
    fallback safety net without clobbering `pull_refs_count` or delta chains.
    """
    if not isinstance(previous_doc, dict):
        return False
    if previous_doc.get("source_provenance") != "github-hosted-sync":
        return False
    prev_head = previous_doc.get("head")
    if isinstance(local_head, str) and local_head and prev_head == local_head:
        return True
    gen_dt = _parse_iso_utc(previous_doc.get("generated_at"))
    if gen_dt is None:
        return False
    now = (now_dt or datetime.now(timezone.utc)).astimezone(timezone.utc)
    age_seconds = (now - gen_dt).total_seconds()
    return -300 <= age_seconds < max_age_seconds


def _read_local_head(root, repo):
    mirror = mirror_path(root, repo)
    if not valid_mirror(mirror):
        return None
    try:
        _head_ref, head, _refs = rehost_publish.collect_refs(mirror)
        return head
    except (OSError, RuntimeError, ValueError):
        return None


def _check_live_sync_preservation(root, repo, bucket):
    staging = tempfile.mkdtemp(prefix="rehost-preserve-check-")
    try:
        previous = rehost_publish._read_previous_doc(bucket, repo, staging)
        if not isinstance(previous, dict):
            return None
        local_head = _read_local_head(root, repo)
        if should_preserve_live_sync(previous, local_head):
            return previous
        return None
    finally:
        shutil.rmtree(staging, ignore_errors=True)


def _write_preserved_sync_marker(root, preserved):
    marker_path = os.path.join(root, PRESERVED_SYNC_FILENAME)
    if not preserved:
        if os.path.exists(marker_path):
            try:
                os.unlink(marker_path)
            except OSError:
                pass
        return
    with open(marker_path, "w", encoding="utf-8") as fh:
        json.dump(preserved, fh, indent=2, sort_keys=True)
        fh.write("\n")


def run_all(root, bucket, *, force_overwrite_live_sync=False):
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
    preserved = {}
    for repo in FLEET_REPOS:
        if not force_overwrite_live_sync:
            try:
                live_doc = _check_live_sync_preservation(root, repo, bucket)
            except (OSError, RuntimeError, ValueError):
                live_doc = None
            if live_doc is not None:
                preserved[repo] = {
                    "generation_id": live_doc.get("generation_id"),
                    "head": live_doc.get("head"),
                    "head_ref": live_doc.get("head_ref"),
                    "generated_at": live_doc.get("generated_at"),
                    "source_provenance": live_doc.get("source_provenance"),
                }
                print(
                    f"github-backup: {repo}: preserving live github-hosted-sync "
                    f"generation {live_doc.get('generation_id')} "
                    f"(head {live_doc.get('head')}, "
                    f"pull_refs={live_doc.get('pull_refs_count', 0)}, "
                    f"incremental={live_doc.get('incremental', False)})"
                )
                continue
        try:
            doc = rehost_publish.publish_repo(repo, root, bucket)
        except (OSError, RuntimeError, ValueError) as exc:
            print(f"github-backup: {repo}: FAILED: {exc}", file=sys.stderr)
            failed = True
            continue
        print(f"github-backup: {repo}: verified rehost publish ({doc['head']})")

    _write_preserved_sync_marker(root, preserved)
    return 1 if failed else 0


def _parser():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument(
        "--bucket", default=rehost_publish.DEFAULT_BUCKET, help="existing R2 bucket"
    )
    parser.add_argument(
        "--root", help="backup tree root (defaults to configured backup_root)"
    )
    parser.add_argument(
        "--force-overwrite-live-sync",
        action="store_true",
        help="overwrite fresh live github-hosted-sync generations instead of preserving them",
    )
    return parser


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    try:
        args = _parser().parse_args(argv)
    except SystemExit as exc:
        return int(exc.code or 0)
    if not rehost_publish.BUCKET_PART.fullmatch(args.bucket):
        print(
            "github-backup: invalid argument: --bucket must be a safe R2 bucket name",
            file=sys.stderr,
        )
        return 2
    root = (
        os.path.abspath(os.path.expanduser(args.root)) if args.root else backup_root()
    )
    return run_all(
        root,
        args.bucket,
        force_overwrite_live_sync=args.force_overwrite_live_sync,
    )


if __name__ == "__main__":
    raise SystemExit(main())
