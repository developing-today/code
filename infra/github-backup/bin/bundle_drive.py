#!/usr/bin/env python3
"""Create, locally verify, upload, and read-back-check one cold bundle
to Google Drive.

Command line: --repo OWNER/REPO --base DRIVE/PATH [--root PATH]. The
rclone remote `gdrive` must already be configured through its
environment variables; this command never reads or prints credentials.
The bundle is uploaded only after bundle_cold's empty-repository verify
and clone-HEAD comparison pass. The Drive layout mirrors the R2 one:
<base>/github-backup/cold-bundles/<owner>/<repo>/<head>-<sha256>.bundle,
so a bundle published by either leg has the same content address.
"""

import argparse
import hashlib
import os
import re
import subprocess
import sys
import tempfile
import time

import bundle_cold
from ghb_common import RUN_TIMEOUT_SECONDS, backup_root, load_plan, mirror_path


def _check_base(base):
    if not base or base != base.strip() or base.startswith("/") or base.endswith("/"):
        raise ValueError("base must be a non-empty Drive path without edge slashes")
    for segment in base.split("/"):
        if segment in ("", ".", ".."):
            raise ValueError(f"base contains an unsafe path segment: {segment!r}")
        if any(ord(ch) < 32 for ch in segment):
            raise ValueError("base contains a control character")


# A provider 429 can outlive rclone's own retry loop (#35496). Only the
# immutable, content-addressed bundle and its readback use this helper.
THROTTLE_DELAYS = (30, 90)
THROTTLED = re.compile(r"\bHTTP(?:/\S+| response code| error)?[: ]+429\b", re.I)


def _run_rclone(args):
    deadline = time.monotonic() + RUN_TIMEOUT_SECONDS
    for attempt in range(len(THROTTLE_DELAYS) + 1):
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise RuntimeError("Drive bundle transfer timed out")
        try:
            result = subprocess.run(
                ["rclone", *args],
                capture_output=True,
                text=True,
                timeout=remaining,
            )
        except subprocess.TimeoutExpired as exc:
            raise RuntimeError("Drive bundle transfer timed out") from exc
        if result.returncode == 0:
            return
        detail = result.stderr.strip() or result.stdout.strip()
        if not THROTTLED.search(detail):
            raise RuntimeError(f"rclone {' '.join(args)} failed: {detail[:400]}")
        if attempt == len(THROTTLE_DELAYS):
            break
        delay = THROTTLE_DELAYS[attempt]
        if time.monotonic() + delay >= deadline:
            break
        print(f"github-backup: Drive HTTP 429, retrying in {delay}s", file=sys.stderr)
        time.sleep(delay)
    raise RuntimeError("Drive bundle transfer failed: HTTP 429 within retry limit")


def upload_repo(repo, root, base):
    """Publish a locally verified bundle to Drive and compare the bytes."""
    parts = repo.split("/")
    if len(parts) != 2 or not all(
        bundle_cold.REPO_PART.fullmatch(part) for part in parts
    ):
        raise ValueError("repo must be OWNER/REPO using safe path components")
    _check_base(base)

    plan, _problems = load_plan(root)
    if not any(item["repo"] == repo for item in plan):
        raise ValueError(f"{repo} is not in the backup plan")

    mirror = mirror_path(root, repo)
    bundle_dir = os.path.join(root, "cold-bundles", *parts[:-1])
    os.makedirs(bundle_dir, exist_ok=True)
    fd, bundle = tempfile.mkstemp(
        prefix=parts[-1] + ".", suffix=".bundle", dir=bundle_dir
    )
    os.close(fd)
    os.unlink(bundle)
    readback = None
    try:
        result = bundle_cold.create_bundle(mirror, bundle)
        digest = hashlib.sha256()
        with open(bundle, "rb") as artifact:
            for chunk in iter(lambda: artifact.read(1024 * 1024), b""):
                digest.update(chunk)
        bundle_sha256 = digest.hexdigest()
        # Content-addressing avoids replacing an earlier verified backup when
        # the same repository advances; a repeated identical artifact is safe.
        remote = (
            f"gdrive:{base}/github-backup/cold-bundles/{parts[0]}/{parts[1]}/"
            f"{result['head']}-{bundle_sha256}.bundle"
        )
        _run_rclone(["copyto", bundle, remote])
        fd, readback = tempfile.mkstemp(prefix=".drive-readback-", dir=bundle_dir)
        os.close(fd)
        _run_rclone(["copyto", remote, readback])
        downloaded = hashlib.sha256()
        with open(readback, "rb") as artifact:
            for chunk in iter(lambda: artifact.read(1024 * 1024), b""):
                downloaded.update(chunk)
        if downloaded.hexdigest() != bundle_sha256:
            raise RuntimeError(
                f"downloaded Drive bundle SHA-256 does not match: {remote}"
            )
        return {
            "status": result["status"],
            "head": result["head"],
            "remote": remote,
            "sha256": bundle_sha256,
        }
    finally:
        # Remote verified objects are the retained backups; mirrors remain the
        # source for rebuilding a local staged bundle on the next run.
        for artifact in (readback, bundle):
            if artifact is not None:
                try:
                    os.unlink(artifact)
                except FileNotFoundError:
                    pass


def _parser():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument(
        "--repo", required=True, help="planned repository as OWNER/REPO"
    )
    parser.add_argument(
        "--base",
        required=True,
        help="Drive folder path the bundles land under "
        "(e.g. 'R2 Migration (2026-12-21)/supabase-backups')",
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
    try:
        result = upload_repo(args.repo, root, args.base)
    except (OSError, RuntimeError, ValueError) as exc:
        print(f"github-backup: {args.repo}: {exc}", file=sys.stderr)
        return 1
    print(
        f"github-backup: {args.repo}: verified Drive bundle at {result['remote']} "
        f"({result['head']})"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
