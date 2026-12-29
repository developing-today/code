#!/usr/bin/env python3
"""Plan and optionally move exact encrypted Hatch config snapshots to Drive."""

import argparse
import json
import os
import re
import subprocess
import sys

SOURCE = (
    "s3:https://234b866b99ce2b142d7963d8d139cbfa.r2.cloudflarestorage.com/"
    "supabase-backups/restic-sandbox-config"
)
TARGET = (
    "rclone:backupdrive:R2 Migration (2026-12-21)/"
    "supabase-backups/restic-sandbox-config"
)
SNAPSHOT_PATH = "/home/hatch/.config"
MAX_RESTORE_BYTES = 256 * 1024 * 1024


class Refusal(Exception):
    pass


def full_id(value):
    return isinstance(value, str) and bool(re.fullmatch(r"[0-9a-f]{64}", value))


def restic(repo, env, command, *args, parse=True):
    # Copy skips only the source read lock; Restic still append-locks Drive.
    opts = [] if command in {"init", "backup"} else ["--no-lock"]
    result = subprocess.run(
        ["restic", "--no-cache", *opts, "--repo", repo, command, *args],
        env=env,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        timeout=600 if command == "copy" else 60,
        check=False,
    )
    if result.returncode:
        raise Refusal(f"restic {command} failed (exit {result.returncode})")
    return json.loads(result.stdout) if parse else None


def signature(snapshot):
    return (snapshot["time"], snapshot["tree"], tuple(snapshot["paths"]))


def snapshot_rows(repo, env):
    rows = restic(repo, env, "snapshots", "--json")
    if not isinstance(rows, list) or any(not full_id(x.get("id")) for x in rows):
        raise Refusal("invalid snapshot metadata")
    return rows


def checked_copy(args):
    env = os.environ.copy()
    if not all(
        env.get(name)
        for name in (
            "RESTIC_PASSWORD",
            "RESTIC_FROM_PASSWORD",
            "AWS_ACCESS_KEY_ID",
            "AWS_SECRET_ACCESS_KEY",
        )
    ):
        raise Refusal("missing scoped Restic/R2 environment credentials")
    from_env = env | {"RESTIC_PASSWORD": env["RESTIC_FROM_PASSWORD"]}
    current_source = restic(SOURCE, from_env, "cat", "config").get("id")
    current_target = restic(TARGET, env, "cat", "config").get("id")
    if (
        current_source != args.source_repo_id
        or current_target != args.target_repo_id
        or current_source == current_target
    ):
        raise Refusal("repository identities do not match the two pinned repos")

    src_rows = snapshot_rows(SOURCE, from_env)
    dst_rows = snapshot_rows(TARGET, env)
    source = {x["id"]: x for x in src_rows}
    present = {signature(x) for x in dst_rows}
    dst_ids = {x["id"] for x in dst_rows}
    if not dst_ids:
        raise Refusal("destination history is empty")
    requested = []
    for sid in args.snapshot:
        row = source.get(sid)
        if (
            row is None
            or row.get("paths") != [SNAPSHOT_PATH]
            or not full_id(row.get("tree"))
        ):
            raise Refusal("selected snapshot is absent or not exact Hatch config scope")
        requested.append(row)
    missing = [x for x in requested if signature(x) not in present]
    missing_ids = [x["id"] for x in missing]
    total = 0
    for sid in missing_ids:
        stats = restic(
            SOURCE, from_env, "stats", "--json", "--mode", "restore-size", sid
        )
        estimate = stats.get("total_size")
        if type(estimate) is not int or estimate <= 0:
            raise Refusal("snapshot size could not be bounded")
        total += estimate
    if total > MAX_RESTORE_BYTES:
        raise Refusal(
            "selected snapshots exceed the conservative 256 MiB restore-size cap"
        )
    print(
        f"selected={len(requested)} missing={len(missing)} restore_size_bytes={total}",
        flush=True,
    )
    if not args.execute:
        return
    if missing_ids:
        restic(TARGET, env, "copy", "--from-repo", SOURCE, *missing_ids, parse=False)

    # Preserve existing destination IDs and require identical snapshot contents
    # (tree + scope + time). Re-read the copied tree through the Drive backend;
    # don't output the sensitive directory names or the tree metadata.
    source_after = {x["id"]: signature(x) for x in snapshot_rows(SOURCE, from_env)}
    destination_after = snapshot_rows(TARGET, env)
    if not dst_ids.issubset({x["id"] for x in destination_after}):
        raise Refusal("destination history changed during copy")
    readback = {signature(x): x for x in destination_after}
    for x in requested:
        sig = signature(x)
        if source_after.get(x["id"]) != sig or sig not in readback:
            raise Refusal("snapshot lineage or content could not be verified")
        copied = readback[sig]
        if x in missing and (copied.get("original") or copied.get("id")) not in {
            x.get("original") or x["id"],
            x["id"],
        }:
            raise Refusal("copied snapshot has unexpected original lineage")
        # "cat tree" takes a snapshot selector, not a tree object hash.
        tree = restic(TARGET, env, "cat", "blob", x["tree"])
        if not isinstance(tree.get("nodes"), list) or not tree["nodes"]:
            raise Refusal("Drive tree readback is empty or invalid")
    print("HATCH_CONFIG_DRIVE_DELTA_VERIFIED")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-repo-id", required=True)
    parser.add_argument("--target-repo-id", required=True)
    parser.add_argument("--snapshot", action="append", required=True)
    parser.add_argument(
        "--execute", action="store_true", help="copy; default is read-only"
    )
    args = parser.parse_args()
    ids = [args.source_repo_id, args.target_repo_id, *args.snapshot]
    if (
        len(set(args.snapshot)) != len(args.snapshot)
        or len(args.snapshot) > 2
        or not all(full_id(x) for x in ids)
    ):
        parser.error(
            "require pinned full repo IDs and one or two unique full snapshot IDs"
        )
    try:
        checked_copy(args)
    except (
        Refusal,
        OSError,
        ValueError,
        TypeError,
        KeyError,
        subprocess.TimeoutExpired,
    ) as e:
        print(
            f"refused: {e}"
            if isinstance(e, Refusal)
            else "refused: invalid Restic response",
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
