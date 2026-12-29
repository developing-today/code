#!/usr/bin/env python3
"""Offline manifest and batch planner. It invokes no backup or network tools."""

import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import stat

SOURCE = "supabase-backups/restic-sandbox-home/"
ARCHIVE = "hatch-home-r2-retirement-archive-v1"
BASELINE_COUNT = 2309


class PlanError(Exception):
    """Safe, aggregate-only diagnostics."""


def oid(value):
    if not isinstance(value, str) or not re.fullmatch("[a-f0-9]{64}", value):
        raise PlanError("Invalid full identifier")
    return value


def snapshot(row):
    paths = row["paths"]
    if not isinstance(paths, list) or not paths:
        raise PlanError("Invalid backup scope")
    for raw in paths:
        path = PurePosixPath(raw)
        if (
            not path.is_relative_to("/home/hatch")
            or len(path.parts) < 4
            or ".." in path.parts
        ):
            raise PlanError("Unexpected backup scope")
    tags = row.get("tags") or []
    if not isinstance(tags, list) or "sandbox-home" not in tags:
        raise PlanError("Unexpected snapshot tags")
    for field in ("time", "hostname"):
        if not isinstance(row[field], str) or not row[field]:
            raise PlanError("Missing snapshot identity metadata")
    report = {
        "origin": oid(row.get("original") or row["id"]),
        "tree": oid(row["tree"]),
        "time": row["time"],
        "hostname": row["hostname"],
        "username": row.get("username", ""),
        "uid": row.get("uid", 0),
        "gid": row.get("gid", 0),
        "excludes": row.get("excludes") or [],
        "paths": sorted(paths),
        "tags": sorted(tags),
    }
    return oid(row["id"]), report


def catalog(rows):
    if not isinstance(rows, list):
        raise PlanError("Snapshot catalog must be a JSON array")
    out = {}
    for row in rows:
        ident, report = snapshot(row)
        if ident in out:
            raise PlanError("Duplicate snapshot ID")
        out[ident] = report
    return out


def seal(source_config, archive_config, source_rows, expected_count=BASELINE_COUNT):
    source_id, archive_id = oid(source_config["id"]), oid(archive_config["id"])
    if source_id == archive_id:
        raise PlanError("Source and archive repository IDs must differ")
    if not source_config.get("chunker_polynomial") or source_config[
        "chunker_polynomial"
    ] != archive_config.get("chunker_polynomial"):
        raise PlanError("Archive chunker parameters must match the source")
    snapshots = catalog(source_rows)
    if len(snapshots) != expected_count or not snapshots:
        raise PlanError(
            "Snapshot count changed; review and freeze an explicit new inventory"
        )
    fingerprints = {signature(item) for item in snapshots.values()}
    if len(fingerprints) != len(snapshots):
        raise PlanError("Source snapshots have ambiguous copy lineage")
    return {
        "version": 1,
        "source": SOURCE,
        "archive": ARCHIVE,
        "source_id": source_id,
        "archive_id": archive_id,
        "snapshots": snapshots,
    }


def signature(row):
    return json.dumps(row, sort_keys=True, separators=(",", ":"), ensure_ascii=True)


def missing(manifest, source_config, archive_config, source_rows, archive_rows):
    if (manifest.get("version"), manifest.get("source"), manifest.get("archive")) != (
        1,
        SOURCE,
        ARCHIVE,
    ):
        raise PlanError("Manifest is not for the designated HOME archive")
    expected = seal(
        source_config, archive_config, source_rows, len(manifest["snapshots"])
    )
    if manifest != expected:
        raise PlanError("Pinned repository or snapshot metadata changed")
    destination = catalog(archive_rows)
    archived = {signature(item) for item in destination.values()}
    pinned = {signature(item) for item in manifest["snapshots"].values()}
    if archived - pinned or len(archived) != len(destination):
        raise PlanError("Archive contains unexpected snapshots or duplicate lineage")
    return sorted(
        sid
        for sid, item in manifest["snapshots"].items()
        if signature(item) not in archived
    )


def write_private(path, data):
    if stat.S_IMODE(path.parent.stat().st_mode) & 0o077:
        raise PlanError("Output directory must be private")
    fd = os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
    with os.fdopen(fd, "wb") as stream:
        stream.write(data)


def read_json(path):
    with path.open("rb") as stream:
        return json.load(stream)


def cli():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("mode", choices=["seal", "plan", "verify"])
    for name in ("source-config", "archive-config", "source-snapshots", "manifest"):
        p.add_argument("--" + name, required=True, type=Path)
    p.add_argument("--archive-snapshots", type=Path)
    p.add_argument("--manifest-sha256")
    p.add_argument("--batch-file", type=Path)
    p.add_argument("--batch-size", type=int, default=32)
    p.add_argument("--expected-count", type=int, default=BASELINE_COUNT)
    args = p.parse_args()
    source = read_json(args.source_config)
    archive = read_json(args.archive_config)
    source_snapshots = read_json(args.source_snapshots)
    if args.mode == "seal":
        result = seal(source, archive, source_snapshots, args.expected_count)
        raw = (json.dumps(result, sort_keys=True, ensure_ascii=True) + "\n").encode()
        write_private(args.manifest, raw)
        print(
            "HOME snapshot count:",
            len(result["snapshots"]),
            "manifest SHA-256:",
            hashlib.sha256(raw).hexdigest(),
        )
        return 0
    if not args.archive_snapshots:
        raise PlanError("Archive metadata is required")
    raw = args.manifest.read_bytes()
    if hashlib.sha256(raw).hexdigest() != oid(args.manifest_sha256):
        raise PlanError("Manifest checksum does not match reviewed fingerprint")
    todo = missing(
        json.loads(raw),
        source,
        archive,
        source_snapshots,
        read_json(args.archive_snapshots),
    )
    print("HOME snapshots missing:", len(todo))
    if args.mode == "verify":
        return 1 if todo else 0
    if not args.batch_file or not 1 <= args.batch_size <= 64:
        raise PlanError(
            "A private output file and batch size from 1 to 64 are required"
        )
    batch = todo[: args.batch_size]
    write_private(args.batch_file, ("".join(sid + "\n" for sid in batch)).encode())
    print("Selected for next batch:", len(batch))
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(cli())
    except PlanError as err:
        raise SystemExit(str(err)) from None
    except (KeyError, OSError, TypeError, ValueError) as err:
        raise SystemExit(f"Manifest planning failed: {type(err).__name__}") from None
