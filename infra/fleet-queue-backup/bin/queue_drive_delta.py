#!/usr/bin/env python3
"""Publish or reconstruct a verified, upload-incremental Fleet Queue backup.

The live export is still a complete logical view. The private Drive repository
shares immutable compressed chunks; manifests are independently restorable.
"""

import argparse
import gzip
import hashlib
import io
import json
import re
import subprocess
import tempfile
import zlib
from pathlib import Path

from export_queue_snapshot_to_file import verify

MIN_CHUNK = 256 * 1024
MAX_CHUNK = 4 * 1024 * 1024
MAX_COMPRESSED = MAX_CHUNK + 8192
MAX_CHUNKS = 16384
HEX = re.compile(r"[0-9a-f]{64}")
SNAPSHOT_ID = re.compile(r"[0-9]+-[0-9]+")
MANIFEST = "verified.json"
CHUNK_DIR = "delta-chunks-v2"


def chunks(stream, minimum=MIN_CHUNK, maximum=MAX_CHUNK):
    """Anchor on line content, not a file offset that shifts after an edit."""
    buf = bytearray()
    while line := stream.readline(maximum):
        if buf and len(buf) + len(line) > maximum:
            yield bytes(buf)
            buf.clear()
        buf.extend(line)
        if len(buf) >= minimum and (zlib.crc32(line) & 511) == 0:
            yield bytes(buf)
            buf.clear()
    if buf:
        yield bytes(buf)


def compressed(data):
    out = io.BytesIO()
    with gzip.GzipFile(fileobj=out, mode="wb", mtime=0, compresslevel=5) as gz:
        gz.write(data)
    return out.getvalue()


def check_manifest(record):
    if (
        record.get("format") != 2
        or record.get("source") != "fleet-queue"
        or record.get("archive") != "delta-gzip-sql"
        or not isinstance(record.get("exported_at"), str)
        or not isinstance(record.get("tables"), dict)
        or not {"tasks", "leases", "events"}.issubset(record["tables"])
        or type(record["tables"]["tasks"]) is not int
        or record["tables"]["tasks"] < 1
        or not isinstance(record.get("chunks"), list)
        or not 0 < len(record["chunks"]) <= MAX_CHUNKS
        or not isinstance(record.get("sql_sha256"), str)
        or not HEX.fullmatch(record["sql_sha256"])
    ):
        raise ValueError("invalid delta manifest")
    for chunk in record["chunks"]:
        if (
            not isinstance(chunk, dict)
            or not isinstance(chunk.get("sha256"), str)
            or not HEX.fullmatch(chunk["sha256"])
            or type(chunk.get("bytes")) is not int
            or not 0 < chunk["bytes"] <= MAX_COMPRESSED
        ):
            raise ValueError("invalid delta chunk")
    if record.get("archive_bytes") != sum(chunk["bytes"] for chunk in record["chunks"]):
        raise ValueError("invalid delta archive size")


def rclone(*args, missing=False):
    result = subprocess.run(
        ["rclone", *args], capture_output=True, check=False, timeout=900
    )
    if missing and result.returncode == 3:
        return b""
    if result.returncode != 0:
        raise RuntimeError("Drive command failed")
    return result.stdout


def chunk_name(chunk):
    return chunk["sha256"] + ".sql.gz"


def listing(base):
    lines = (
        rclone(
            "lsf", "--files-only", "--format", "ps", f"{base}/{CHUNK_DIR}", missing=True
        )
        .decode()
        .splitlines()
    )
    found = {}
    for line in lines:
        name, _, size = line.rpartition(";")
        if not name.endswith(".sql.gz") or not HEX.fullmatch(name[:-7]):
            continue
        if name in found:
            raise RuntimeError("Drive contains ambiguous delta chunks")
        found[name] = int(size)
    return found


def check_available(base, record):
    check_manifest(record)
    found = listing(base)
    if any(found.get(chunk_name(c)) != c["bytes"] for c in record["chunks"]):
        raise RuntimeError("missing or wrong-sized committed Drive delta chunk")


def assemble(base, record, archive):
    check_manifest(record)
    sql_sha = hashlib.sha256()
    with (
        tempfile.TemporaryDirectory(dir=archive.parent) as scratch,
        archive.open("xb") as out,
    ):
        archive.chmod(0o600)
        work = Path(scratch)
        names = sorted({chunk_name(chunk) for chunk in record["chunks"]})
        refs = work / "refs"
        refs.write_text("".join(name + "\n" for name in names))
        downloaded = work / "parts"
        rclone(
            "copy",
            "--files-from-raw",
            str(refs),
            "--transfers",
            "8",
            f"{base}/{CHUNK_DIR}",
            str(downloaded),
        )
        for chunk in record["chunks"]:
            with (downloaded / chunk_name(chunk)).open("rb") as f:
                data = f.read(chunk["bytes"] + 1)
            if (
                len(data) != chunk["bytes"]
                or hashlib.sha256(data).hexdigest() != chunk["sha256"]
            ):
                raise RuntimeError("Drive chunk integrity check failed")
            # Bound expansion; a digest in an untrusted manifest isn't a size limit.
            with gzip.GzipFile(fileobj=io.BytesIO(data), mode="rb") as gz:
                raw = gz.read(MAX_CHUNK + 1)
            if len(raw) > MAX_CHUNK:
                raise RuntimeError("Drive chunk expands past its bound")
            sql_sha.update(raw)
            out.write(data)
    if sql_sha.hexdigest() != record["sql_sha256"]:
        raise RuntimeError("Drive reconstructed SQL digest differs")


def publish(local, base, snapshot_id):
    if not SNAPSHOT_ID.fullmatch(snapshot_id):
        raise ValueError("invalid snapshot ID")
    local_record = json.loads((local / MANIFEST).read_text())
    source = local / "queue.sql.gz"
    with source.open("rb") as fd:
        if hashlib.file_digest(fd, "sha256").hexdigest() != local_record["sha256"]:
            raise RuntimeError("local verified archive changed")
    record = {
        "format": 2,
        "source": local_record["source"],
        "exported_at": local_record["exported_at"],
        "tables": local_record["tables"],
        "archive": "delta-gzip-sql",
        "archive_bytes": 0,
        "chunks": [],
    }
    sql_sha = hashlib.sha256()
    with tempfile.TemporaryDirectory(dir=local) as scratch:
        work = Path(scratch)
        with gzip.open(source, "rb") as stream:
            for raw in chunks(stream):
                sql_sha.update(raw)
                data = compressed(raw)
                chunk = {"sha256": hashlib.sha256(data).hexdigest(), "bytes": len(data)}
                record["chunks"].append(chunk)
                record["archive_bytes"] += len(data)
                path = work / chunk_name(chunk)
                if not path.exists():
                    path.write_bytes(data)
        record["sql_sha256"] = sql_sha.hexdigest()
        check_manifest(record)
        found = listing(base)
        new = {}
        for chunk in record["chunks"]:
            name = chunk_name(chunk)
            if name in found:
                if found[name] != chunk["bytes"]:
                    raise RuntimeError("existing Drive chunk differs in size")
            else:
                new[name] = chunk["bytes"]
        if new:
            refs = work / "upload-refs"
            refs.write_text("".join(name + "\n" for name in sorted(new)))
            rclone(
                "copy",
                "--immutable",
                "--files-from-raw",
                str(refs),
                "--transfers",
                "8",
                str(work),
                f"{base}/{CHUNK_DIR}",
            )
        uploaded = len(new)
        uploaded_bytes = sum(new.values())
        archive = work / "readback.sql.gz"
        assemble(base, record, archive)
        verify(
            archive, record["tables"], record["exported_at"], work / "readback.sqlite3"
        )
        manifest = work / MANIFEST
        manifest.write_text(json.dumps(record, sort_keys=True) + "\n")
        destination = f"{base}/{snapshot_id}/{MANIFEST}"
        rclone("copyto", "--immutable", str(manifest), destination)
        if rclone("cat", destination) != manifest.read_bytes():
            raise RuntimeError("Drive delta manifest readback differs")
        print(
            f"Fleet Queue Drive delta: {uploaded} new chunks / {uploaded_bytes} bytes uploaded; "
            f"{len(record['chunks'])} chunks restored from Drive"
        )
        print(
            "FLEET_QUEUE_DRIVE_SNAPSHOT_VERIFIED: Drive delta readback restored to scratch SQLite."
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="mode", required=True)
    p = sub.add_parser("publish")
    p.add_argument("local", type=Path)
    p.add_argument("base")
    p.add_argument("snapshot_id")
    p = sub.add_parser("check-available")
    p.add_argument("base")
    p = sub.add_parser("reconstruct")
    p.add_argument("base")
    p.add_argument("snapshot_id")
    p.add_argument("output", type=Path)
    args = parser.parse_args()
    if args.mode == "publish":
        publish(args.local, args.base, args.snapshot_id)
    elif args.mode == "check-available":
        import sys

        check_available(args.base, json.load(sys.stdin))
    else:
        if not SNAPSHOT_ID.fullmatch(args.snapshot_id):
            raise ValueError("invalid snapshot ID")
        record = json.loads(rclone("cat", f"{args.base}/{args.snapshot_id}/{MANIFEST}"))
        # Publish a local output only after checking the complete scratch restore.
        with tempfile.TemporaryDirectory(dir=args.output.parent) as scratch:
            work = Path(scratch)
            archive = work / "readback.sql.gz"
            assemble(args.base, record, archive)
            verify(
                archive,
                record["tables"],
                record["exported_at"],
                work / "readback.sqlite3",
            )
            args.output.hardlink_to(archive)


if __name__ == "__main__":
    try:
        main()
    except Exception as exc:
        raise SystemExit(
            f"Fleet Queue Drive delta failed ({type(exc).__name__}); inspect the backup before cleanup"
        ) from None
