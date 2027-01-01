#!/usr/bin/env python3
"""cold-store reaper v1: archive files into Google Drive as immutable,
content-addressed bundles of concatenated per-object zstd frames.

Stdlib only. Compression/decompression is delegated to the `zstd` CLI,
and S3 downloads that urllib cannot deliver whole fall back to the
`curl` CLI (see s3_get_object).

Identity model (see README.md): the OAuth app holds ONLY the drive.file
scope, so it can see nothing but files/folders it creates itself. On first
run it creates its own root folder ("Cold Store Reaper") and remembers the
folder IDs in state.json. Folder IDs created by any other app are invisible
to it and are never used.

Secrets: client_id / client_secret / refresh_token live in credentials.json
(mode 600) under the cold-store home. They are loaded, never printed.

Pagination contract (#6622): a paged read is complete, bounded, or
says so. (1) The cursor/token is validated where read — type and
progress (a truncated page must hand back a usable, advancing
token). (2) The volume is bounded: every listing loop carries the
LIST_MAX_PAGES / LIST_MAX_RESULTS bound, whose breach is an error
naming the listing. (3) Truncation is never silent: a listing
either completes, fails closed, or says it stopped. The closing
inventory that dispositioned every paginated loop in the repo is
on issue #6623.
"""

from __future__ import annotations

import argparse
import contextlib
import fcntl
import gzip
import hashlib
import hmac
import http.client
import json
import mimetypes
import os
import re
import sqlite3
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET
from datetime import datetime, timedelta, timezone
from pathlib import Path

SCHEMA_PATH = Path(__file__).with_name("schema.sql")

DRIVE_SCOPE = "https://www.googleapis.com/auth/drive.file"
AUTH_URL_BASE = "https://accounts.google.com/o/oauth2/v2/auth"
DEFAULT_TOKEN_URL = "https://oauth2.googleapis.com/token"
DEFAULT_DRIVE_BASE = "https://www.googleapis.com/drive/v3"
DEFAULT_UPLOAD_BASE = "https://www.googleapis.com"  # + /upload/drive/v3/files
REDIRECT_URI = "http://localhost"

ROOT_FOLDER_NAME = "Cold Store Reaper"
SUBFOLDERS = ("bundles", "manifests", "db-backups")

# DB-backup class (DESIGN.md section 5): nightly dumps live unbundled under
# db-backups/<db>/, one subfolder per database.
BACKUP_DBS = ("turso", "d1")
# Retired families: no longer filed, but dumps already under
# db-backups/<db>/ stay listable, retrievable and under retention.
# Their folder is found, never created.
LEGACY_BACKUP_DBS = ("supabase",)
READ_BACKUP_DBS = BACKUP_DBS + LEGACY_BACKUP_DBS
# Backup families whose folder holds one file per source database per
# run, named <family>-<stamp>-<database>.<ext>: retention runs per
# source database (keyed by the name after the stamp), not across the
# family. export-turso.sh files every Turso database into db-backups/
# turso/ each night; read as one series, "newest per day" kept one
# database's export per night and trashed the rest (2026-11-17: keep
# 20, prune 37 of that night's 38 fresh exports).
PER_SOURCE_RETENTION_DBS = frozenset({"turso"})

BACKUP_FRESHNESS_META_PREFIX = "backup_freshness:"
DRIVE_SHORTCUT_MIME = "application/vnd.google-apps.shortcut"
_BACKUP_PREFIX_RE = re.compile(r"^([a-z0-9-]+)-(\d{8}T\d{6}Z)-(.+)$")
_BACKUP_SUFFIX_RE = re.compile(r"\.(?:db\.gz|sql\.gz|gz|db|sql)$", re.IGNORECASE)
_FRESHNESS_CHUNK_BYTES = 64 * 1024


def backup_source_from_filename(db_name: str, filename: str) -> str:
    """Derive a canonical source database identifier from a backup filename."""
    base = Path(filename).name
    m = _BACKUP_PREFIX_RE.match(base)
    if m and m.group(1) == db_name:
        base = m.group(3)
    stem = _BACKUP_SUFFIX_RE.sub("", base)
    return stem or Path(filename).name


def _parse_backup_stamp_iso(filename: str) -> str | None:
    m = _BACKUP_PREFIX_RE.match(Path(filename).name)
    if not m:
        return None
    try:
        dt = datetime.strptime(m.group(2), "%Y%m%dT%H%M%SZ").replace(
            tzinfo=timezone.utc
        )
    except ValueError:
        return None
    return dt.isoformat().replace("+00:00", "Z")


def _parse_iso_utc(raw: str | None) -> datetime | None:
    if not raw or not isinstance(raw, str):
        return None
    try:
        dt = datetime.fromisoformat(raw.replace("Z", "+00:00"))
    except ValueError:
        return None
    if dt.tzinfo is None:
        return None
    return dt.astimezone(timezone.utc)


def measure_backup_payload(path: Path) -> tuple[str, int]:
    """Return (sha256_hex, byte_count) of the logical backup payload in constant memory.

    Gzip-compressed backups (detected by magic bytes 1f 8b or .gz suffix) are
    stream-decompressed so identical logical SQLite/SQL payloads produce the
    same digest regardless of gzip header mtime. Corrupt or truncated gzip
    files fail closed with ColdStoreError.
    """
    src = Path(path)
    if not src.is_file():
        raise ColdStoreError(f"not a file: {src}")
    with src.open("rb") as raw_fh:
        head = raw_fh.read(2)
    is_gzip = head == b"\x1f\x8b" or src.name.lower().endswith(".gz")
    h = hashlib.sha256()
    total = 0
    if is_gzip:
        try:
            with gzip.open(src, "rb") as gz_fh:
                while True:
                    chunk = gz_fh.read(_FRESHNESS_CHUNK_BYTES)
                    if not chunk:
                        break
                    h.update(chunk)
                    total += len(chunk)
        except (OSError, EOFError, ValueError) as exc:
            raise ColdStoreError(
                f"corrupt or truncated gzip backup {src.name}: {exc}"
            ) from exc
    else:
        with src.open("rb") as raw_fh:
            while True:
                chunk = raw_fh.read(_FRESHNESS_CHUNK_BYTES)
                if not chunk:
                    break
                h.update(chunk)
                total += len(chunk)
    return h.hexdigest(), total


def update_freshness_record(
    prev: dict | None,
    *,
    family: str,
    source: str,
    backup_name: str,
    uploaded_at: str,
    compressed_bytes: int,
    payload_bytes: int,
    payload_sha256: str,
) -> dict:
    """Update a per-source freshness record from a newly verified backup upload."""
    if prev and prev.get("last_payload_sha256") == payload_sha256:
        unchanged_streak = int(prev.get("unchanged_streak", 1)) + 1
        first_seen_at = prev.get("first_seen_at") or uploaded_at
        prev_distinct_payload_bytes = prev.get("prev_distinct_payload_bytes")
    else:
        unchanged_streak = 1
        first_seen_at = uploaded_at
        prev_distinct_payload_bytes = (
            int(prev["last_payload_bytes"])
            if prev and prev.get("last_payload_bytes") is not None
            else None
        )
    peak_bytes = max(
        int(prev.get("peak_payload_bytes", 0)) if prev else 0,
        int(payload_bytes),
    )
    return {
        "family": family,
        "source": source,
        "last_name": backup_name,
        "last_uploaded_at": uploaded_at,
        "last_compressed_bytes": int(compressed_bytes),
        "last_payload_bytes": int(payload_bytes),
        "last_payload_sha256": payload_sha256,
        "first_seen_at": first_seen_at,
        "unchanged_streak": unchanged_streak,
        "prev_distinct_payload_bytes": prev_distinct_payload_bytes,
        "peak_payload_bytes": peak_bytes,
    }


def update_reference_freshness_record(
    prev: dict,
    *,
    family: str,
    source: str,
    backup_name: str,
    verified_at: str,
    payload_bytes: int,
    payload_sha256: str,
) -> dict:
    """Record a new verified dated reference without claiming an upload.

    The caller must already have verified the physical backup and new reference
    with Drive. Only an identical, same-source, newer logical point qualifies.
    Keep physical storage and upload time distinct from logical freshness.
    """
    physical = _parse_iso_utc(prev.get("last_uploaded_at"))
    previous = _parse_iso_utc(
        prev.get("last_verified_at", prev.get("last_uploaded_at"))
    )
    verified = _parse_iso_utc(verified_at)
    stamp = _parse_iso_utc(_parse_backup_stamp_iso(backup_name))
    if (
        family != "turso"
        or prev.get("family") != family
        or prev.get("source") != source
        or Path(backup_name).name != backup_name
        or not backup_name.startswith(f"{family}-")
        or backup_source_from_filename(family, backup_name) != source
        or backup_name == prev.get("last_name")
        or type(payload_bytes) is not int
        or payload_bytes <= 0
        or prev.get("last_payload_bytes") != payload_bytes
        or not isinstance(payload_sha256, str)
        or not re.fullmatch(r"[0-9a-f]{64}", payload_sha256)
        or prev.get("last_payload_sha256") != payload_sha256
        or type(prev.get("last_compressed_bytes")) is not int
        or prev["last_compressed_bytes"] <= 0
        or physical is None
        or previous is None
        or verified is None
        or stamp is None
        or stamp != verified.replace(microsecond=0)
        or previous < physical
        or verified <= previous
    ):
        raise ColdStoreError(
            "reference freshness requires an identical verified newer backup"
        )
    record = update_freshness_record(
        prev,
        family=family,
        source=source,
        backup_name=backup_name,
        uploaded_at=verified_at,
        compressed_bytes=prev["last_compressed_bytes"],
        payload_bytes=payload_bytes,
        payload_sha256=payload_sha256,
    )
    record["last_uploaded_at"] = prev["last_uploaded_at"]
    record["last_verified_at"] = verified_at
    return record


def evaluate_backup_health(
    records: list[dict],
    *,
    now: datetime,
    max_unchanged_runs: int = 7,
    max_unchanged_days: float = 7.0,
    min_size_ratio: float = 0.5,
    max_age_hours: float = 36.0,
    static_dbs: frozenset[str] = frozenset(),
) -> dict:
    """Evaluate backup freshness records for empty, sparse, frozen, and overdue anomalies."""
    if now.tzinfo is None:
        raise ValueError("now must be timezone-aware")
    now_utc = now.astimezone(timezone.utc)
    anomalies: list[dict] = []
    sources_out: list[dict] = []

    for rec in sorted(
        records, key=lambda r: (str(r.get("family", "")), str(r.get("source", "")))
    ):
        family = str(rec.get("family", ""))
        source = str(rec.get("source", ""))
        key = f"{family}:{source}"
        is_static = source in static_dbs or key in static_dbs
        issues: list[str] = []

        payload_bytes = int(rec.get("last_payload_bytes", 0))
        prev_distinct = rec.get("prev_distinct_payload_bytes")
        unchanged_streak = int(rec.get("unchanged_streak", 1))
        last_dt = _parse_iso_utc(
            rec.get("last_verified_at", rec.get("last_uploaded_at"))
        )
        first_dt = _parse_iso_utc(rec.get("first_seen_at")) or last_dt

        age_hours = (
            (now_utc - last_dt).total_seconds() / 3600.0
            if last_dt is not None
            else None
        )
        unchanged_days = (
            (last_dt - first_dt).total_seconds() / 86400.0
            if last_dt is not None and first_dt is not None
            else 0.0
        )

        if payload_bytes <= 0:
            issues.append("empty_payload")
        if prev_distinct is not None and int(prev_distinct) > 0:
            ratio = payload_bytes / int(prev_distinct)
            if ratio < min_size_ratio:
                issues.append("sparse_collapse")
        if not is_static and (
            unchanged_streak >= max_unchanged_runs
            or unchanged_days >= max_unchanged_days
        ):
            issues.append("frozen")
        if age_hours is None or age_hours < 0 or age_hours > max_age_hours:
            issues.append("overdue")

        entry = {
            "family": family,
            "source": source,
            "last_name": rec.get("last_name", ""),
            "last_uploaded_at": rec.get("last_uploaded_at"),
            "last_verified_at": rec.get(
                "last_verified_at", rec.get("last_uploaded_at")
            ),
            "last_payload_bytes": payload_bytes,
            "last_payload_sha256": rec.get("last_payload_sha256", ""),
            "prev_distinct_payload_bytes": prev_distinct,
            "unchanged_streak": unchanged_streak,
            "unchanged_days": round(max(0.0, unchanged_days), 3),
            "age_hours": round(age_hours, 3) if age_hours is not None else None,
            "static": is_static,
            "issues": issues,
            "healthy": len(issues) == 0,
        }
        sources_out.append(entry)
        if issues:
            anomalies.append(entry)

    return {
        "checked_at": now_utc.isoformat().replace("+00:00", "Z"),
        "total": len(sources_out),
        "healthy_count": len(sources_out) - len(anomalies),
        "anomaly_count": len(anomalies),
        "healthy": len(anomalies) == 0,
        "anomalies": anomalies,
        "sources": sources_out,
    }


def scan_backup_archive_dir(archive_dir: Path, *, family: str = "turso") -> list[dict]:
    """Scan backup archive files in chronological order and build freshness records."""
    root = Path(archive_dir)
    if not root.is_dir():
        raise ColdStoreError(f"archive directory not found: {root}")
    candidates: list[tuple[str, Path]] = []
    for p in root.iterdir():
        if not p.is_file():
            continue
        if not _BACKUP_SUFFIX_RE.search(p.name):
            continue
        stamp = _parse_backup_stamp_iso(p.name)
        if stamp is None:
            stamp = (
                datetime.fromtimestamp(p.stat().st_mtime, tz=timezone.utc)
                .isoformat()
                .replace("+00:00", "Z")
            )
        candidates.append((stamp, p))
    candidates.sort(key=lambda pair: (pair[0], pair[1].name))
    by_source: dict[str, dict] = {}
    for stamp, p in candidates:
        source = backup_source_from_filename(family, p.name)
        sha, nbytes = measure_backup_payload(p)
        by_source[source] = update_freshness_record(
            by_source.get(source),
            family=family,
            source=source,
            backup_name=p.name,
            uploaded_at=stamp,
            compressed_bytes=p.stat().st_size,
            payload_bytes=nbytes,
            payload_sha256=sha,
        )
    return [by_source[k] for k in sorted(by_source)]


# Manifest sync target (DESIGN.md section 3): the hosted copy of this schema lives
# in Cloudflare D1. The token comes from the environment only; the account
# and database IDs are non-secret and default to the cold-store database.
DEFAULT_D1_BASE = "https://api.cloudflare.com/client/v4"
DEFAULT_CF_ACCOUNT_ID = "234b866b99ce2b142d7963d8d139cbfa"
DEFAULT_CF_D1_DATABASE_ID = "15d5f460-835c-4f24-b229-222908a5b30c"
MANIFEST_TABLES = ("objects", "bundles", "members", "transfer_ledger", "meta")
# D1 allows at most 100 bound parameters per query. A sync statement batches
# whole rows, so it costs rows x columns parameters: a flat row batch (50
# rows x 8 columns for objects = 400 params) is rejected once a table grows.
# Batch size is therefore computed per table from its column count against
# a 90-parameter budget, keeping headroom under the hard limit.
D1_MAX_PARAMS_PER_QUERY = 100

# Listing bounds (#6602): the Drive and S3 listing loops already refuse
# stuck/repeated continuation tokens, but a stream of FRESH tokens pages
# forever. Legitimate backup folders/buckets are orders of magnitude
# below these caps (Drive pages hold 1000 entries, S3 pages up to 1000
# keys), so crossing one means the endpoint is not terminating the
# listing — fail loudly instead of looping.
LIST_MAX_PAGES = 10_000
LIST_MAX_RESULTS = 1_000_000
D1_SYNC_PARAM_BUDGET = 90
# D1 answers a burst of REST queries with HTTP 429 ("Your account is
# generating too much load on D1 DBs") or 503 when it is shedding load.
# Nov 19: one 429 in the middle of a 47-statement sync failed the whole
# nightly sync-manifest step, though the account was far below its
# limits. Every sync statement is an idempotent upsert, so the same
# statement is simply sent again after a pause: Retry-After when D1
# gives one (capped), otherwise D1_SYNC_BACKOFF_SECONDS x attempt.
D1_SYNC_ATTEMPTS = 5
D1_SYNC_RETRY_STATUSES = (429, 503)
D1_SYNC_BACKOFF_SECONDS = 2.0
D1_SYNC_BACKOFF_CAP_SECONDS = 30.0


# R2 (DESIGN.md sections 4-5): the supabase-backups bucket (a legacy
# R2 bucket name) is the first eviction trial bucket. Access is the S3 API at the account's R2 host, with
# bucket-scoped credentials from the environment only.
DEFAULT_R2_HOST = "234b866b99ce2b142d7963d8d139cbfa.r2.cloudflarestorage.com"
DEFAULT_R2_BUCKET = "supabase-backups"
R2_SIGNING_REGION = "auto"  # R2 is region-agnostic; SigV4 still needs one
S3_GET_ATTEMPTS = 3
# The curl fallback for S3 downloads (s3_get_object) is a last resort
# for objects urllib cannot deliver whole; it gets one attempt and a
# generous timeout — the objects it exists for are the large ones.
S3_CURL_TIMEOUT_SECONDS = 900
# Transport-level retries inside the S3 layer (LIST/GET/DELETE are all
# idempotent). Through some egress proxies, urllib responses are
# intermittently truncated mid-body or the connection drops outright;
# http_request surfaces those as the exceptions below, and before this
# retry existed they escaped _s3_request as raw tracebacks that killed
# the caller at the LIST step. Only S3 requests retry — Drive and the
# other http_request callers keep their own semantics.
S3_TRANSPORT_ATTEMPTS = 4
S3_TRANSPORT_BACKOFF_SECONDS = 0.5  # x attempt number, capped below
S3_TRANSPORT_BACKOFF_CAP_SECONDS = 5.0
# A reset during the request-send phase is wrapped by urllib into a
# URLError, which http_request converts to ColdStoreError; _s3_request
# adds ColdStoreError to this tuple at call time (the class is defined
# further down). Its try covers only the http_request call, so no
# other ColdStoreError can be caught by the retry.
S3_TRANSPORT_ERRORS = (
    http.client.IncompleteRead,
    http.client.RemoteDisconnected,
    http.client.BadStatusLine,
    ConnectionResetError,
)


def s3_error_message(body: bytes) -> str:
    """Best-effort <Message> extraction from an S3 XML error body."""
    m = re.search(rb"<Message>([^<]+)</Message>", body or b"")
    if m:
        return m.group(1).decode("utf-8", "replace")
    text = (body or b"").decode("utf-8", "replace").strip()
    return text[:200] if text else "no error detail in response body"


def _scrub_secrets(text: str, *values: str) -> str:
    """Replace credential values in text destined for an error
    message. The curl fallback passes credentials in argv (visible in
    the local process list, like any CLI); they must still never land
    in logs or error text."""
    for v in values:
        if v:
            text = text.replace(v, "***")
    return text


def _header_value(headers: dict, name: str):
    for k, v in headers.items():
        if k.lower() == name.lower():
            return v
    return None


def _xml_local(tag: str) -> str:
    return tag.rsplit("}", 1)[-1]


def _parse_s3_list_page(body: bytes):
    """One ListObjectsV2 page -> (objects, is_truncated, next_token).

    Namespace-agnostic (S3 replies carry a default xmlns; a stub may
    omit it). Each object is {key, size, last_modified}; last_modified
    is an aware datetime, or None when absent/unparseable — callers
    treat None as oldest, never as 'now'.
    """
    try:
        root = ET.fromstring(body)
    except ET.ParseError as exc:
        raise ColdStoreError(f"s3 list page is not well-formed XML: {exc}") from exc
    if _xml_local(root.tag) != "ListBucketResult":
        raise ColdStoreError(
            "s3 list page root is "
            f"{_xml_local(root.tag)!r}, expected 'ListBucketResult' "
            "(refusing to read a non-listing body as an empty bucket)"
        )
    objects = []
    truncated = False
    token = None
    for child in root:
        name = _xml_local(child.tag)
        if name == "IsTruncated":
            truncated = (child.text or "").strip().lower() == "true"
        elif name == "NextContinuationToken":
            token = child.text
        elif name == "Contents":
            fields = {_xml_local(c.tag): c.text for c in child}
            stamp = None
            raw = fields.get("LastModified")
            if raw:
                try:
                    stamp = datetime.fromisoformat(raw.replace("Z", "+00:00"))
                except ValueError:
                    stamp = None
                if stamp is not None and stamp.tzinfo is None:
                    # Offset-less = zone unknown = unparseable (the
                    # aware-or-None contract above): never reinterpret
                    # it as UTC, because eviction deletes objects and
                    # must not act on a stamp whose zone is unknown.
                    # None reads as oldest/too-young downstream, which
                    # is non-evictable by construction (#2110).
                    stamp = None
            raw_size = fields.get("Size")
            if raw_size is None or raw_size.strip() == "":
                size = 0
            else:
                try:
                    size = int(raw_size.strip())
                except ValueError:
                    raise ColdStoreError(
                        "s3 list page Contents entry "
                        f"{fields.get('Key') or ''!r} has a non-numeric "
                        f"Size {raw_size!r}"
                    ) from None
                if size < 0:
                    raise ColdStoreError(
                        "s3 list page Contents entry "
                        f"{fields.get('Key') or ''!r} has a negative "
                        f"Size {raw_size!r}"
                    )
            objects.append(
                {
                    "key": fields.get("Key") or "",
                    "size": size,
                    "last_modified": stamp,
                }
            )
    return objects, truncated, token


def content_hash_from_key(key: str) -> str | None:
    """The content sha256 a content-addressed R2 key carries, or None.

    Trial-bucket keys look like pg/muse-dev/2026/10/<sha256>.api.jsonl.zst:
    the basename's first dot-segment is the hash when it is 64-hex —
    the same hash the manifest keys objects by.
    """
    stem = key.rsplit("/", 1)[-1].split(".", 1)[0]
    if re.fullmatch(r"[0-9a-f]{64}", stem):
        return stem
    return None


def d1_sync_batch_rows(ncols: int) -> int:
    """Rows per sync statement for a table with ncols columns."""
    return max(1, D1_SYNC_PARAM_BUDGET // ncols)


def _d1_first_error_message(payload) -> str | None:
    """The API's own message from a D1 response payload, or None when the
    payload does not carry one in the expected shape: a dict whose
    "errors" is a list whose first entry is a dict with a message.
    Never raises, whatever shape the payload actually has."""
    if not isinstance(payload, dict):
        return None
    errors = payload.get("errors")
    if isinstance(errors, list) and errors and isinstance(errors[0], dict):
        message = errors[0].get("message")
        if message:
            return str(message)
    return None


def _d1_parse_payload(resp: bytes, what: str):
    """Parse a D1 response body that must be a JSON object. A non-JSON
    body or a non-object payload raises ColdStoreError naming the
    unexpected shape, never a bare ValueError/AttributeError."""
    try:
        payload = json.loads(resp) if resp else {}
    except (ValueError, TypeError):
        raise ColdStoreError(f"{what}: non-JSON body") from None
    if not isinstance(payload, dict):
        raise ColdStoreError(f"{what}: non-object body ({type(payload).__name__})")
    return payload


def _drive_parse_object(resp: bytes, what: str) -> dict:
    """Parse a Drive success body that must be a JSON object."""
    try:
        payload = json.loads(resp)
    except (ValueError, TypeError):
        raise ColdStoreError(f"{what}: non-JSON body") from None
    if not isinstance(payload, dict):
        raise ColdStoreError(f"{what}: non-object body ({type(payload).__name__})")
    return payload


def _drive_required_string(payload: dict, key: str, what: str) -> str:
    value = payload.get(key)
    if not isinstance(value, str) or not value:
        raise ColdStoreError(f"{what}: missing or invalid {key}")
    return value


def _drive_size(value, what: str) -> int:
    """Parse Drive's decimal-string size without accepting lossy coercions."""
    if isinstance(value, bool):
        raise ColdStoreError(f"{what}: invalid size")
    if isinstance(value, int):
        size = value
    elif isinstance(value, str) and value.isascii() and value.isdigit():
        size = int(value)
    else:
        raise ColdStoreError(f"{what}: invalid size")
    if size < 0:
        raise ColdStoreError(f"{what}: invalid size")
    return size


def _drive_files(payload: dict, what: str, require_size: bool = False) -> list[dict]:
    files = payload.get("files", [])
    if not isinstance(files, list):
        raise ColdStoreError(f"{what}: files is not a list")
    for i, entry in enumerate(files):
        entry_what = f"{what}: files[{i}]"
        if not isinstance(entry, dict):
            raise ColdStoreError(
                f"{entry_what}: expected object, got {type(entry).__name__}"
            )
        _drive_required_string(entry, "id", entry_what)
        _drive_required_string(entry, "name", entry_what)
        if require_size or "size" in entry:
            _drive_size(entry.get("size"), f"{entry_what}.size")
    return files


def _drive_optional_string(payload: dict, key: str, what: str, default):
    if key not in payload:
        return default
    value = payload[key]
    if value is None and default is None:
        return None
    if not isinstance(value, str):
        raise ColdStoreError(f"{what}: invalid {key}")
    return value


def d1_error_message(resp: bytes) -> str:
    """Best-effort extraction of the D1 API's own error text from a
    response body, so a sync failure is diagnosable from the CLI output
    alone instead of just an HTTP status."""
    try:
        payload = json.loads(resp) if resp else {}
    except (ValueError, TypeError):
        payload = {}
    message = _d1_first_error_message(payload)
    if message:
        return message
    text = (resp or b"").decode("utf-8", "replace").strip()
    return text[:200] if text else "no error detail in response body"


# Design constant: bundles are sealed at this size in the full reaper;
# `pack` packs exactly what it is given regardless of size.
BUNDLE_TARGET_BYTES = 8 * 1024 * 1024 * 1024  # 8 GiB
UPLOAD_CHUNK_BYTES = 8 * 1024 * 1024

FOLDER_MIME = "application/vnd.google-apps.folder"


class ColdStoreError(Exception):
    pass


def _json_shape(value) -> str:
    """Human name for a parsed JSON value's shape, for error messages."""
    if value is None:
        return "null"
    if isinstance(value, bool):
        return "a boolean"
    if isinstance(value, dict):
        return "an object"
    if isinstance(value, list):
        return "a list"
    if isinstance(value, str):
        return "a string"
    if isinstance(value, (int, float)):
        return "a number"
    return type(value).__name__


def utcnow_str() -> str:
    """SQLite datetime('now') compatible format (UTC, second precision)."""
    return datetime.now(timezone.utc).strftime("%Y-%m-%d %H:%M:%S")


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1024 * 1024), b""):
            h.update(block)
    return h.hexdigest()


def md5_file(path: Path) -> str:
    h = hashlib.md5()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1024 * 1024), b""):
            h.update(block)
    return h.hexdigest()


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


_OPENER = urllib.request.build_opener(_NoRedirect)


def http_request(method, url, headers=None, data=None, timeout=120):
    """Minimal HTTP helper. Returns (status, headers, body_bytes).

    Redirects are NOT followed: Drive resumable uploads answer chunk PUTs
    with 308 + a Range header, which is a protocol response, not a redirect.
    HTTP error statuses are returned the same way (never raised), so callers
    decide what each status means. No header or body is ever logged here:
    callers pass Authorization headers and token-endpoint bodies.
    """
    req = urllib.request.Request(url, data=data, method=method, headers=headers or {})
    try:
        with _OPENER.open(req, timeout=timeout) as resp:
            return resp.status, dict(resp.headers), resp.read()
    except urllib.error.HTTPError as e:
        return e.code, dict(e.headers or {}), e.read()
    except urllib.error.URLError as e:
        raise ColdStoreError(
            f"network error talking to {urllib.parse.urlparse(url).netloc}: {e.reason}"
        )


class ColdStore:
    def __init__(
        self,
        home: Path,
        token_url=None,
        drive_base=None,
        upload_base=None,
        zstd=None,
        d1_base=None,
        s3_base=None,
        curl=None,
    ):
        self.home = Path(home)
        self.credentials_path = self.home / "credentials.json"
        self.state_path = self.home / "state.json"
        self.manifest_path = self.home / "manifest.sqlite"
        self.bundles_dir = self.home / "bundles"
        self.token_url = token_url or os.environ.get(
            "COLD_STORE_TOKEN_URL", DEFAULT_TOKEN_URL
        )
        self.drive_base = (
            drive_base or os.environ.get("COLD_STORE_DRIVE_BASE", DEFAULT_DRIVE_BASE)
        ).rstrip("/")
        self.upload_base = (
            upload_base or os.environ.get("COLD_STORE_UPLOAD_BASE", DEFAULT_UPLOAD_BASE)
        ).rstrip("/")
        self.d1_base = (
            d1_base or os.environ.get("COLD_STORE_D1_BASE", DEFAULT_D1_BASE)
        ).rstrip("/")
        self.s3_base = (
            s3_base
            or os.environ.get("COLD_STORE_S3_BASE")
            or ("https://" + os.environ.get("COLD_STORE_R2_HOST", DEFAULT_R2_HOST))
        ).rstrip("/")
        candidate = zstd or os.environ.get("COLD_STORE_ZSTD") or "/usr/local/bin/zstd"
        if not Path(candidate).exists():
            candidate = "zstd"  # fall back to PATH lookup
        self.zstd = candidate
        # curl is the S3 download fallback of last resort
        # (s3_get_object); PATH lookup unless overridden, like zstd.
        self.curl = curl or os.environ.get("COLD_STORE_CURL") or "curl"
        self._access_token = None
        self._access_token_expires_at = 0.0
        # Injectable so tests can zero it: transport-retry backoff for
        # the S3 layer (see _s3_request).
        self.s3_backoff_seconds = S3_TRANSPORT_BACKOFF_SECONDS
        # Injectable so tests can zero it: the pause between D1 sync
        # retries after a 429/503 (see _d1_sync_post).
        self.d1_backoff_seconds = D1_SYNC_BACKOFF_SECONDS

    # ------------------------------------------------------------------ init
    def init(self) -> dict:
        self.home.mkdir(parents=True, exist_ok=True)
        os.chmod(self.home, 0o700)
        self.bundles_dir.mkdir(exist_ok=True)
        created = []
        if not self.credentials_path.exists():
            template = {"client_id": "", "client_secret": "", "refresh_token": ""}
            self._write_private_json(self.credentials_path, template)
            created.append("credentials.json (template — fill from Bitwarden)")
        if not self.state_path.exists():
            self._write_private_json(self.state_path, {})
            created.append("state.json")
        had_manifest = self.manifest_path.exists()
        self.db()  # creates manifest.sqlite with the schema
        if not had_manifest:
            created.append("manifest.sqlite")
        return {"home": str(self.home), "created": created}

    def _write_private_json(self, path: Path, obj: dict) -> None:
        # Atomic write (#3279): serialize to a temp file in the same
        # directory, fsync, then os.replace onto the destination, so a
        # crash at any point leaves either the old or the new complete
        # document - never a torn one. Temp file is 0600 (mkstemp) and
        # the destination keeps 0600 after the replace.
        fd, tmp_name = tempfile.mkstemp(
            dir=path.parent, prefix=path.name + ".", suffix=".tmp"
        )
        tmp = Path(tmp_name)
        try:
            with os.fdopen(fd, "w") as f:
                json.dump(obj, f, indent=2)
                f.write("\n")
                f.flush()
                os.fsync(f.fileno())
            os.replace(tmp, path)
        except BaseException:
            tmp.unlink(missing_ok=True)
            raise
        os.chmod(path, 0o600)

    # ------------------------------------------------------------ credentials
    def load_credentials(self) -> dict:
        if not self.credentials_path.exists():
            raise ColdStoreError(
                f"no credentials at {self.credentials_path} — run `cold-store init`, "
                "then fill it from Bitwarden (never commit this file)"
            )
        try:
            creds = json.loads(self.credentials_path.read_text())
        except (json.JSONDecodeError, UnicodeDecodeError) as e:
            raise ColdStoreError(
                f"credentials.json at {self.credentials_path} is corrupt "
                f"(invalid JSON: {e}) - repair or delete the file and "
                "re-run `cold-store init`, then refill it from Bitwarden"
            ) from e
        if not isinstance(creds, dict):
            raise ColdStoreError(
                f"credentials.json at {self.credentials_path} has an "
                f"unexpected shape (expected a JSON object, got "
                f"{_json_shape(creds)}) - repair or delete the file and "
                "re-run `cold-store init`, then refill it from Bitwarden"
            )
        for key in ("client_id", "client_secret", "refresh_token"):
            if key in creds and not isinstance(creds[key], str):
                raise ColdStoreError(
                    f"credentials.json at {self.credentials_path} has a "
                    f"non-string {key} (got {_json_shape(creds[key])}) - "
                    "repair the file and refill it from Bitwarden "
                    "(credential values must be strings)"
                )
        for key in ("client_id", "client_secret"):
            if not creds.get(key):
                raise ColdStoreError(f"credentials.json is missing {key}")
        return creds

    def load_state(self) -> dict:
        if self.state_path.exists():
            try:
                state = json.loads(self.state_path.read_text())
            except (json.JSONDecodeError, UnicodeDecodeError) as e:
                raise ColdStoreError(
                    f"state.json at {self.state_path} is corrupt "
                    f"(invalid JSON: {e}) - repair the file, or delete "
                    "it and let the next run rebuild folder state"
                ) from e
            if not isinstance(state, dict):
                raise ColdStoreError(
                    f"state.json at {self.state_path} has an unexpected "
                    f"shape (expected a JSON object, got "
                    f"{_json_shape(state)}) - repair the file, or delete "
                    "it and let the next run rebuild folder state"
                )
            if "folders" in state:
                folders = state["folders"]
                if not isinstance(folders, dict):
                    raise ColdStoreError(
                        f"state.json at {self.state_path} has an "
                        f"unexpected shape (folders must be a JSON "
                        f"object mapping names to folder ids, got "
                        f"{_json_shape(folders)}) - repair the file, or "
                        "delete it and let the next run rebuild folder "
                        "state"
                    )
                for name, folder_id in folders.items():
                    if not isinstance(folder_id, str):
                        raise ColdStoreError(
                            f"state.json at {self.state_path} has an "
                            f"unexpected shape (folder id for {name!r} "
                            f"must be a string, got "
                            f"{_json_shape(folder_id)}) - repair the "
                            "file, or delete it and let the next run "
                            "rebuild folder state"
                        )
            return state
        return {}

    def save_state(self, state: dict) -> None:
        # state.json is written 0600 like credentials.json, and it must
        # never carry credential material: drop any access_token a
        # pre-#940 state file may still hold (tokens live in memory only).
        state = {k: v for k, v in state.items() if k != "access_token"}
        self._write_private_json(self.state_path, state)

    # ------------------------------------------------------------------- db
    def db(self) -> sqlite3.Connection:
        conn = sqlite3.connect(self.manifest_path)
        conn.row_factory = sqlite3.Row
        conn.execute("PRAGMA foreign_keys = ON")
        if not self.manifest_path.exists() or self._schema_missing(conn):
            conn.executescript(SCHEMA_PATH.read_text())
            conn.commit()
        self._migrate_ledger_trash(conn)
        self._migrate_objects_evicted(conn)
        return conn

    @staticmethod
    def _migrate_ledger_trash(conn) -> None:
        """Let pre-v3 manifests record prune rows: rebuild transfer_ledger
        with the current schema.sql definition if its CHECK predates the
        'trash' direction. No-op for fresh or already-migrated databases."""
        row = conn.execute(
            "SELECT sql FROM sqlite_master WHERE type='table' AND name='transfer_ledger'"
        ).fetchone()
        if row is None or "trash" in (row["sql"] or ""):
            return
        text = SCHEMA_PATH.read_text()
        create = re.search(
            r"CREATE TABLE IF NOT EXISTS transfer_ledger \(.*?\);", text, re.S
        )
        index = re.search(r"CREATE INDEX IF NOT EXISTS idx_ledger_ts[^;]*;", text)
        if create is None or index is None:
            raise ColdStoreError("schema.sql is missing the transfer_ledger definition")
        conn.execute("ALTER TABLE transfer_ledger RENAME TO transfer_ledger_pre_trash")
        conn.execute(create.group(0))
        conn.execute(
            "INSERT INTO transfer_ledger (id, ts, direction, bytes, kind, ref)"
            " SELECT id, ts, direction, bytes, kind, ref FROM transfer_ledger_pre_trash"
        )
        conn.execute("DROP TABLE transfer_ledger_pre_trash")
        conn.execute(index.group(0))
        conn.commit()

    @staticmethod
    def _migrate_objects_evicted(conn) -> None:
        """Let pre-v4 manifests record the 'evicted' object state:
        rebuild objects with the current schema.sql CHECK if its CHECK
        predates 'evicted'. members references objects by name, so the
        new table is built under a scratch name, copied into, and
        renamed over the dropped original — with foreign keys off,
        because dropping a referenced parent would otherwise fail.
        No-op for fresh or already-migrated databases."""
        row = conn.execute(
            "SELECT sql FROM sqlite_master WHERE type='table' AND name='objects'"
        ).fetchone()
        if row is None or "'evicted'" in (row["sql"] or ""):
            return
        text = SCHEMA_PATH.read_text()
        create = re.search(r"CREATE TABLE IF NOT EXISTS objects \(.*?\);", text, re.S)
        index = re.search(r"CREATE INDEX IF NOT EXISTS idx_objects_state[^;]*;", text)
        if create is None or index is None:
            raise ColdStoreError("schema.sql is missing the objects definition")
        cols = [r["name"] for r in conn.execute("PRAGMA table_info(objects)")]
        collist = ", ".join(cols)
        if conn.in_transaction:
            conn.commit()
        conn.execute("PRAGMA foreign_keys = OFF")
        try:
            conn.execute(create.group(0).replace("objects", "objects_new", 1))
            conn.execute(
                f"INSERT INTO objects_new ({collist}) SELECT {collist} FROM objects"
            )
            conn.execute("DROP TABLE objects")
            conn.execute("ALTER TABLE objects_new RENAME TO objects")
            conn.execute(index.group(0))
            conn.commit()
        finally:
            conn.execute("PRAGMA foreign_keys = ON")

    @staticmethod
    def _schema_missing(conn) -> bool:
        row = conn.execute(
            "SELECT count(*) AS n FROM sqlite_master WHERE type='table' AND name='objects'"
        ).fetchone()
        return row["n"] == 0

    def ledger_add(
        self, conn, direction: str, nbytes: int, kind: str, ref: str
    ) -> None:
        conn.execute(
            "INSERT INTO transfer_ledger (ts, direction, bytes, kind, ref) VALUES (?, ?, ?, ?, ?)",
            (utcnow_str(), direction, nbytes, kind, ref),
        )

    # ------------------------------------------------------- upload limits
    @staticmethod
    def _upload_accounting(conn) -> dict:
        """The guardrail accounting shared by `status` and enforcement
        (#938): rolling-24h upload bytes from the transfer ledger,
        verified cold bytes in Drive, and the two meta limits. One
        implementation, so the readout and the refusal can never
        disagree."""
        up_24h = conn.execute(
            "SELECT coalesce(sum(bytes),0) n FROM transfer_ledger"
            " WHERE direction='upload' AND ts >= datetime('now','-1 day')"
        ).fetchone()["n"]
        cold_bytes = conn.execute(
            "SELECT coalesce(sum(bytes),0) n FROM bundles WHERE state='verified'"
        ).fetchone()["n"]
        # #1028: backups live unbundled in Drive and never enter the
        # bundles table, so bundle bytes alone leave the project budget
        # blind to the one class that grows nightly. The transfer
        # ledger records both sides of that flow — every put_backup
        # writes an upload/backup-upload row and prune_backups writes a
        # trash/backup-prune row per trashed file — so backup bytes in
        # Drive are the all-time difference (the ledger is never
        # pruned; only the daily hard stop above uses a 24h window).
        # A backup trashed manually in Drive, outside prune-backups,
        # is not decremented: the total then overcounts and the budget
        # refuses earlier, never later.
        backup_uploaded = conn.execute(
            "SELECT coalesce(sum(bytes),0) n FROM transfer_ledger"
            " WHERE direction='upload' AND kind='backup-upload'"
        ).fetchone()["n"]
        backup_pruned = conn.execute(
            "SELECT coalesce(sum(bytes),0) n FROM transfer_ledger"
            " WHERE direction='trash' AND kind='backup-prune'"
        ).fetchone()["n"]
        backup_bytes = max(0, backup_uploaded - backup_pruned)
        meta = {
            r["key"]: r["value"] for r in conn.execute("SELECT key, value FROM meta")
        }
        return {
            "uploads_24h_bytes": up_24h,
            "cold_bytes": cold_bytes,
            "backup_bytes": backup_bytes,
            "daily_upload_hard_stop_bytes": int(
                meta.get("daily_upload_hard_stop_bytes", "700000000000")
            ),
            "project_budget_bytes": int(meta.get("project_budget_bytes", "0")),
        }

    def _check_upload_limits(self, conn, nbytes: int, what: str) -> None:
        """Refuse a transfer BEFORE any bytes are uploaded when it would
        cross the daily upload hard stop (rolling-24h ledger uploads +
        this transfer) or the project budget (verified cold bytes +
        backup bytes (#1028) + this transfer). Raises ColdStoreError
        naming the limit, the current usage, and the refused size."""
        acct = self._upload_accounting(conn)
        up_24h = acct["uploads_24h_bytes"]
        hard_stop = acct["daily_upload_hard_stop_bytes"]
        if up_24h + nbytes > hard_stop:
            raise ColdStoreError(
                f"{what} refused: daily upload hard stop — {up_24h} B uploaded "
                f"in the last 24h + this {nbytes} B transfer would cross the "
                f"{hard_stop} B daily_upload_hard_stop_bytes limit"
            )
        cold_bytes = acct["cold_bytes"]
        backup_bytes = acct["backup_bytes"]
        budget = acct["project_budget_bytes"]
        if budget and cold_bytes + backup_bytes + nbytes > budget:
            raise ColdStoreError(
                f"{what} refused: project budget — {cold_bytes} B verified "
                f"cold in Drive + {backup_bytes} B backups in Drive + this "
                f"{nbytes} B transfer would cross the "
                f"{budget} B project_budget_bytes limit"
            )

    # ------------------------------------------------------------------ auth
    def auth_url(self) -> str:
        creds = self.load_credentials()
        params = {
            "client_id": creds["client_id"],
            "redirect_uri": REDIRECT_URI,
            "response_type": "code",
            "scope": DRIVE_SCOPE,
            "access_type": "offline",
            "prompt": "consent",
        }
        return AUTH_URL_BASE + "?" + urllib.parse.urlencode(params)

    def auth_exchange(self, code: str) -> dict:
        creds = self.load_credentials()
        body = urllib.parse.urlencode(
            {
                "code": code,
                "client_id": creds["client_id"],
                "client_secret": creds["client_secret"],
                "redirect_uri": REDIRECT_URI,
                "grant_type": "authorization_code",
            }
        ).encode()
        status, _headers, resp = http_request(
            "POST",
            self.token_url,
            headers={"Content-Type": "application/x-www-form-urlencoded"},
            data=body,
        )
        if status != 200:
            raise ColdStoreError(f"token exchange failed (HTTP {status})")
        payload = _d1_parse_payload(resp, "token exchange response")
        refresh = payload.get("refresh_token")
        if not refresh:
            raise ColdStoreError(
                "token response contained no refresh_token — re-run the grant "
                "from `cold-store auth-url` (prompt=consent is required)"
            )
        if not isinstance(refresh, str):
            raise ColdStoreError(
                "token response refresh_token is not a string "
                f"({type(refresh).__name__}) — refusing to store it; re-run "
                "the grant from `cold-store auth-url`"
            )
        creds["refresh_token"] = refresh
        self._write_private_json(self.credentials_path, creds)
        return {"stored": "refresh_token", "expires_in": payload.get("expires_in")}

    def access_token(self) -> str:
        # The access token lives in memory only — it is never persisted
        # (state.json used to cache it; see #940). It is re-derived from
        # the refresh token in credentials.json whenever the in-memory
        # copy is missing or about to expire.
        now = datetime.now(timezone.utc).timestamp()
        if self._access_token and self._access_token_expires_at > now + 60:
            return self._access_token
        creds = self.load_credentials()
        if not creds.get("refresh_token"):
            raise ColdStoreError(
                "no refresh_token in credentials.json — complete the grant: "
                "`cold-store auth-url`, then `cold-store auth-exchange --code <code>`"
            )
        body = urllib.parse.urlencode(
            {
                "client_id": creds["client_id"],
                "client_secret": creds["client_secret"],
                "refresh_token": creds["refresh_token"],
                "grant_type": "refresh_token",
            }
        ).encode()
        status, _headers, resp = http_request(
            "POST",
            self.token_url,
            headers={"Content-Type": "application/x-www-form-urlencoded"},
            data=body,
        )
        if status != 200:
            raise ColdStoreError(f"token refresh failed (HTTP {status})")
        payload = _d1_parse_payload(resp, "token refresh response")
        token = payload.get("access_token")
        if not isinstance(token, str) or not token:
            raise ColdStoreError(
                "token refresh response contained no usable access_token "
                f"(got {type(token).__name__})"
            )
        expires_in = payload.get("expires_in", 3600)
        if isinstance(expires_in, bool) or not isinstance(expires_in, (int, float)):
            raise ColdStoreError(
                "token refresh response expires_in is not a number "
                f"({type(expires_in).__name__})"
            )
        self._access_token = token
        self._access_token_expires_at = now + expires_in
        return token

    def _auth_headers(self, extra=None) -> dict:
        headers = {"Authorization": f"Bearer {self.access_token()}"}
        if extra:
            headers.update(extra)
        return headers

    # ----------------------------------------------------------------- drive
    def _find_folder(self, name: str, parent_id: str | None) -> str | None:
        q = f"name = '{name}' and mimeType = '{FOLDER_MIME}' and trashed = false"
        if parent_id:
            q += f" and '{parent_id}' in parents"
        url = (
            self.drive_base
            + "/files?"
            + urllib.parse.urlencode(
                {"q": q, "fields": "files(id,name)", "pageSize": 1}
            )
        )
        status, _h, resp = http_request("GET", url, headers=self._auth_headers())
        if status != 200:
            raise ColdStoreError(f"files.list failed (HTTP {status})")
        what = f"files.list for folder {name!r}"
        files = _drive_files(_drive_parse_object(resp, what), what)
        return files[0]["id"] if files else None

    def _create_folder(self, name: str, parent_id: str | None) -> str:
        meta = {"name": name, "mimeType": FOLDER_MIME}
        if parent_id:
            meta["parents"] = [parent_id]
        status, _h, resp = http_request(
            "POST",
            self.drive_base + "/files",
            headers=self._auth_headers({"Content-Type": "application/json"}),
            data=json.dumps(meta).encode(),
        )
        if status not in (200, 201):
            raise ColdStoreError(f"folder create failed (HTTP {status})")
        what = "folder create"
        return _drive_required_string(_drive_parse_object(resp, what), "id", what)

    def ensure_folders(self) -> dict:
        state = self.load_state()
        folders = dict(state.get("folders") or {})
        if not folders.get("root"):
            folders["root"] = self._find_folder(
                ROOT_FOLDER_NAME, None
            ) or self._create_folder(ROOT_FOLDER_NAME, None)
        for sub in SUBFOLDERS:
            if not folders.get(sub):
                folders[sub] = self._find_folder(
                    sub, folders["root"]
                ) or self._create_folder(sub, folders["root"])
        for db in BACKUP_DBS:
            key = f"db-backups/{db}"
            if not folders.get(key):
                folders[key] = self._find_folder(
                    db, folders["db-backups"]
                ) or self._create_folder(db, folders["db-backups"])
        for db in LEGACY_BACKUP_DBS:
            key = f"db-backups/{db}"
            if not folders.get(key):
                found = self._find_folder(db, folders["db-backups"])
                if found:
                    folders[key] = found
        state["folders"] = folders
        self.save_state(state)
        return folders

    def _folder_id(self, key: str) -> str:
        folders = self.load_state().get("folders") or {}
        if key not in folders:
            folders = self.ensure_folders()
        return folders[key]

    def _legacy_backup_folder_id(self, db: str) -> str | None:
        """Folder id of a retired backup family, or None when this
        install never filed one (legacy folders are never created)."""
        folders = self.load_state().get("folders") or {}
        key = f"db-backups/{db}"
        if key not in folders:
            folders = self.ensure_folders()
        return folders.get(key)

    def _readable_backup_dbs(self) -> list[str]:
        """Active families plus each retired family that has a folder."""
        return list(BACKUP_DBS) + [
            db for db in LEGACY_BACKUP_DBS if self._legacy_backup_folder_id(db)
        ]

    # ------------------------------------------------------------------ pack
    def _run_zstd(self, args, **kwargs):
        try:
            return subprocess.run([self.zstd] + args, **kwargs)
        except FileNotFoundError:
            raise ColdStoreError(f"zstd binary not found (looked for {self.zstd!r})")

    def _compress_to_frame(self, src: Path, frame_path: Path) -> None:
        with open(frame_path, "wb") as out:
            proc = self._run_zstd(
                ["-q", "-f", "-3", "-c", str(src)],
                stdout=out,
                stderr=subprocess.PIPE,
            )
        if proc.returncode != 0:
            raise ColdStoreError(
                f"zstd failed for {src}: {proc.stderr.decode(errors='replace')[:200]}"
            )

    def _decompress_and_hash_frame(self, frame_path: Path) -> tuple[str, int]:
        """SHA-256 and plain size of a compressed frame, streamed.

        Used by pack() to verify the frame decodes to the recorded
        object hash before anything is sealed (#2269). Streaming keeps
        large objects out of memory; the fetch path's in-memory
        decompress_frame is fine for restores but pack must not hold
        every member whole while also writing the bundle.
        """
        try:
            proc = subprocess.Popen(
                [self.zstd, "-q", "-d", "-c", str(frame_path)],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )
        except FileNotFoundError:
            raise ColdStoreError(f"zstd binary not found (looked for {self.zstd!r})")
        h = hashlib.sha256()
        size = 0
        try:
            assert proc.stdout is not None
            for block in iter(lambda: proc.stdout.read(1024 * 1024), b""):
                h.update(block)
                size += len(block)
        finally:
            _, stderr = proc.communicate()
        if proc.returncode != 0:
            raise ColdStoreError(
                f"zstd decompression failed for {frame_path}:"
                f" {stderr.decode(errors='replace')[:200]}"
            )
        return h.hexdigest(), size

    def decompress_frame(self, frame: bytes) -> bytes:
        proc = self._run_zstd(["-q", "-d", "-c"], input=frame, capture_output=True)
        if proc.returncode != 0:
            raise ColdStoreError("zstd decompression failed")
        return proc.stdout

    def pack(self, files: list[str]) -> dict:
        if not files:
            raise ColdStoreError("pack needs at least one file")
        self.bundles_dir.mkdir(parents=True, exist_ok=True)
        tmp_bundle = self.bundles_dir / "bundle.tmp"
        bundle_hash = hashlib.sha256()
        members = []
        offset = 0
        seen_hashes = set()
        frame_path = self.bundles_dir / "frame.tmp"
        try:
            with open(tmp_bundle, "wb") as bundle_out:
                for name in files:
                    src = Path(name)
                    if not src.is_file():
                        raise ColdStoreError(f"not a file: {src}")
                    obj_hash = sha256_file(src)
                    # Members are keyed (bundle_id, object_hash): duplicate
                    # content in one pack call would write a second frame no
                    # member row can ever point at (INSERT OR IGNORE drops
                    # it) while member_count/live_bytes counted it (#963).
                    # Store each distinct object exactly once.
                    if obj_hash in seen_hashes:
                        continue
                    seen_hashes.add(obj_hash)
                    self._compress_to_frame(src, frame_path)
                    # #2269: the hash above and the compression just below
                    # are two separate reads of a mutable source. If the
                    # file changes between the passes, the manifest would
                    # record the old hash while the bundle holds the new
                    # bytes — upload verification (bundle md5/size) cannot
                    # see it, the object is sealed as cold, and every
                    # future fetch rejects the restored bytes with a
                    # SHA-256 mismatch: a silently unrestorable backup.
                    # Verify before sealing that the frame decodes to the
                    # recorded hash, and refuse instead of sealing a
                    # mismatch. The sealed size is the decoded size, not a
                    # third racy stat() of the live source.
                    frame_hash, plain_size = self._decompress_and_hash_frame(frame_path)
                    if frame_hash != obj_hash:
                        raise ColdStoreError(
                            f"source {src} changed during pack: compressed"
                            f" bytes decode to sha256 {frame_hash} but the"
                            f" manifest records {obj_hash} — object NOT sealed"
                        )
                    frame_len = frame_path.stat().st_size
                    with open(frame_path, "rb") as fin:
                        for block in iter(lambda: fin.read(1024 * 1024), b""):
                            bundle_hash.update(block)
                            bundle_out.write(block)
                    frame_path.unlink()
                    members.append(
                        {
                            "hash": obj_hash,
                            "size": plain_size,
                            "content_type": mimetypes.guess_type(src.name)[0],
                            "offset": offset,
                            "length": frame_len,
                        }
                    )
                    offset += frame_len
        except BaseException:
            # Never leave a half-written bundle or a stray frame behind:
            # nothing is sealed until the DB commit below, so a pack that
            # raises (including the #2269 race refusal) must not leave
            # artifacts a later pack could mistake for a sealed bundle.
            with contextlib.suppress(OSError):
                frame_path.unlink()
            with contextlib.suppress(OSError):
                tmp_bundle.unlink()
            raise
        bundle_sha = bundle_hash.hexdigest()
        bundle_id = "b_" + bundle_sha[:16]
        final_path = self.bundles_dir / f"{bundle_id}.csb"
        if final_path.exists():
            tmp_bundle.unlink()
        else:
            tmp_bundle.rename(final_path)
        total_bytes = final_path.stat().st_size
        conn = self.db()
        with conn:
            conn.execute(
                "INSERT OR IGNORE INTO bundles (bundle_id, sha256, bytes, member_count, live_bytes, sealed_at, state)"
                " VALUES (?, ?, ?, ?, ?, ?, 'sealed')",
                (
                    bundle_id,
                    bundle_sha,
                    total_bytes,
                    len(members),
                    sum(m["size"] for m in members),
                    utcnow_str(),
                ),
            )
            for m in members:
                conn.execute(
                    "INSERT OR IGNORE INTO objects (hash, size, content_type, state) VALUES (?, ?, ?, 'staging')",
                    (m["hash"], m["size"], m["content_type"]),
                )
                conn.execute(
                    "INSERT OR IGNORE INTO members (bundle_id, object_hash, offset, length) VALUES (?, ?, ?, ?)",
                    (bundle_id, m["hash"], m["offset"], m["length"]),
                )
        conn.close()
        return {
            "bundle_id": bundle_id,
            "path": str(final_path),
            "bytes": total_bytes,
            "members": len(members),
        }

    # ---------------------------------------------------------------- upload
    def _resumable_upload(
        self,
        path: Path,
        name: str,
        parent_id: str,
        *,
        app_properties: dict | None = None,
    ) -> str:
        total = path.stat().st_size
        meta = {"name": name, "parents": [parent_id]}
        if app_properties is not None:
            meta["appProperties"] = app_properties
        status, headers, _resp = http_request(
            "POST",
            self.upload_base + "/upload/drive/v3/files?uploadType=resumable",
            headers=self._auth_headers(
                {
                    "Content-Type": "application/json; charset=UTF-8",
                    "X-Upload-Content-Type": "application/octet-stream",
                    "X-Upload-Content-Length": str(total),
                }
            ),
            data=json.dumps(meta).encode(),
        )
        if status not in (200, 201):
            raise ColdStoreError(f"resumable session create failed (HTTP {status})")
        session_uri = headers.get("Location") or headers.get("location")
        if not session_uri:
            raise ColdStoreError("resumable session create returned no Location header")
        sent = 0
        stalls = 0
        file_id = None
        with open(path, "rb") as f:
            while sent < total or total == 0:
                chunk = f.read(min(UPLOAD_CHUNK_BYTES, total - sent)) if total else b""
                end = sent + len(chunk) - 1
                content_range = f"bytes {sent}-{end}/{total}" if total else "bytes */0"
                status, headers, resp = http_request(
                    "PUT",
                    session_uri,
                    headers={
                        "Content-Length": str(len(chunk)),
                        "Content-Range": content_range,
                    },
                    data=chunk,
                    timeout=600,
                )
                if status in (200, 201):
                    what = "resumable upload completion"
                    file_id = _drive_required_string(
                        _drive_parse_object(resp, what), "id", what
                    )
                    break
                if status == 308:
                    range_hdr = headers.get("Range") or headers.get("range") or ""
                    # "bytes=0-12345" => next byte is 12346. Progress means
                    # the acknowledged offset strictly increases. A missing
                    # or unparseable Range acknowledges nothing: sent stays
                    # at the last acknowledged offset and the chunk is
                    # resent from there (#2797).
                    try:
                        acknowledged = int(range_hdr.rsplit("-", 1)[1]) + 1
                    except (IndexError, ValueError):
                        acknowledged = sent
                    if acknowledged > sent:
                        sent = acknowledged
                        stalls = 0
                    else:
                        stalls += 1
                        if stalls >= 3:
                            raise ColdStoreError(
                                "resumable upload stalled: server acknowledged "
                                f"{sent} of {total} bytes after 3 consecutive "
                                "non-advancing 308 responses"
                            )
                    f.seek(sent)
                    continue
                raise ColdStoreError(f"chunk upload failed (HTTP {status})")
        if not file_id:
            raise ColdStoreError("upload finished without a file id")
        return file_id

    def upload(self, bundle_ref: str) -> dict:
        conn = self.db()
        row = conn.execute(
            "SELECT * FROM bundles WHERE bundle_id = ?", (bundle_ref,)
        ).fetchone()
        if row is None and Path(bundle_ref).is_file():
            stem = Path(bundle_ref).stem
            row = conn.execute(
                "SELECT * FROM bundles WHERE bundle_id = ?", (stem,)
            ).fetchone()
        if row is None:
            conn.close()
            raise ColdStoreError(f"unknown bundle: {bundle_ref}")
        bundle_id = row["bundle_id"]
        path = self.bundles_dir / f"{bundle_id}.csb"
        if not path.is_file():
            conn.close()
            raise ColdStoreError(f"bundle file missing: {path}")
        if row["state"] == "verified":
            conn.close()
            return {
                "bundle_id": bundle_id,
                "already": "verified",
                "drive_file_id": row["drive_file_id"],
            }
        try:
            self._check_upload_limits(conn, row["bytes"], f"upload of {bundle_id}")
        except ColdStoreError:
            conn.close()
            raise
        with conn:
            conn.execute(
                "UPDATE bundles SET state='uploading' WHERE bundle_id=?", (bundle_id,)
            )
        conn.close()
        file_id = self._resumable_upload(
            path, f"{bundle_id}.csb", self._folder_id("bundles")
        )
        status, _h, resp = http_request(
            "GET",
            self.drive_base
            + f"/files/{file_id}?"
            + urllib.parse.urlencode(
                {
                    "fields": "id,md5Checksum,size,appProperties"
                    if props is not None
                    else "id,md5Checksum,size"
                }
            ),
            headers=self._auth_headers(),
        )
        if status != 200:
            raise ColdStoreError(f"files.get after upload failed (HTTP {status})")
        what = "files.get after upload"
        info = _drive_parse_object(resp, what)
        _drive_required_string(info, "id", what)
        drive_md5 = _drive_required_string(info, "md5Checksum", what)
        local_md5 = md5_file(path)
        drive_size = _drive_size(info.get("size"), f"{what}: metadata")
        if drive_md5 != local_md5 or drive_size != row["bytes"]:
            raise ColdStoreError(
                "verification mismatch: Drive reports size/md5 that differ from "
                "the local bundle — bundle NOT marked verified"
            )
        conn = self.db()
        with conn:
            conn.execute(
                "UPDATE bundles SET state='verified', drive_file_id=?, drive_md5=?, uploaded_at=?"
                " WHERE bundle_id=?",
                (file_id, drive_md5, utcnow_str(), bundle_id),
            )
            conn.execute(
                "UPDATE objects SET state='cold' WHERE hash IN"
                " (SELECT object_hash FROM members WHERE bundle_id=?)",
                (bundle_id,),
            )
            self.ledger_add(conn, "upload", row["bytes"], "bundle", bundle_id)
        conn.close()
        return {"bundle_id": bundle_id, "drive_file_id": file_id, "verified": True}

    # ----------------------------------------------------------------- fetch
    def fetch(self, object_hash: str, out_path: str) -> dict:
        conn = self.db()
        row = conn.execute(
            "SELECT m.offset AS offset, m.length AS length, b.drive_file_id AS drive_file_id,"
            " b.bundle_id AS bundle_id FROM members m JOIN bundles b ON b.bundle_id = m.bundle_id"
            " WHERE m.object_hash = ? AND b.state = 'verified' ORDER BY b.uploaded_at LIMIT 1",
            (object_hash,),
        ).fetchone()
        conn.close()
        if row is None:
            raise ColdStoreError(
                f"object not found in any verified bundle: {object_hash}"
            )
        start, length = row["offset"], row["length"]
        url = self.drive_base + f"/files/{row['drive_file_id']}?alt=media"
        status, _h, resp = http_request(
            "GET",
            url,
            headers=self._auth_headers(
                {"Range": f"bytes={start}-{start + length - 1}"}
            ),
        )
        if status not in (200, 206):
            raise ColdStoreError(f"range download failed (HTTP {status})")
        frame = resp[:length] if status == 200 else resp
        if len(frame) != length:
            raise ColdStoreError(
                f"range download short: got {len(frame)} of {length} bytes"
            )
        data = self.decompress_frame(frame)
        if hashlib.sha256(data).hexdigest() != object_hash:
            raise ColdStoreError(
                "sha256 mismatch after decompression — output NOT written"
            )
        Path(out_path).write_bytes(data)
        conn = self.db()
        with conn:
            self.ledger_add(conn, "download", length, "rehydrate", object_hash)
        conn.close()
        return {
            "hash": object_hash,
            "out": out_path,
            "bytes": len(data),
            "bundle_id": row["bundle_id"],
        }

    # ------------------------------------------------------------- backups
    @contextlib.contextmanager
    def _backup_lock(self, source_key: str | None = None):
        """Serialize pruning against writers, but allow different sources in parallel.

        All scheduled writers and pruners for one Drive folder must share this
        local manifest directory; the lock cannot coordinate independent hosts.
        An opt-in reference writer is supported only with that deployment model.
        """
        root = self.manifest_path.parent

        def acquire(path, mode):
            fd = os.open(
                path, os.O_CREAT | os.O_RDWR | os.O_CLOEXEC | os.O_NOFOLLOW, 0o600
            )
            try:
                fcntl.flock(fd, mode)
            except BaseException:
                os.close(fd)
                raise
            return fd

        shared_fd = acquire(
            root / ".backup-retention.lock",
            fcntl.LOCK_SH if source_key is not None else fcntl.LOCK_EX,
        )
        source_fd = None
        try:
            if source_key is not None:
                digest = hashlib.sha256(source_key.encode()).hexdigest()
                source_fd = acquire(
                    root / f".backup-source-{digest}.lock", fcntl.LOCK_EX
                )
            yield
        finally:
            if source_fd is not None:
                os.close(source_fd)
            os.close(shared_fd)

    def put_backup(
        self, db_name: str, file: str, *, reuse_unchanged: bool = False
    ) -> dict:
        if db_name not in BACKUP_DBS:
            raise ColdStoreError(
                f"unknown backup db {db_name!r} — expected one of {', '.join(BACKUP_DBS)}"
            )
        if reuse_unchanged and db_name != "turso":
            raise ColdStoreError("reference reuse is supported only for Turso backups")
        source = backup_source_from_filename(db_name, Path(file).name)
        with self._backup_lock(f"{db_name}:{source}"):
            return self._put_backup_locked(
                db_name, file, reuse_unchanged=reuse_unchanged
            )

    def _backup_file_by_name(self, folder_id: str, name: str) -> dict | None:
        if "'" in name or "\\" in name:
            raise ColdStoreError("invalid dated backup name")
        q = f"'{folder_id}' in parents and name = '{name}' and trashed = false"
        fields = "nextPageToken,files(id,name,size,mimeType,parents,trashed,shortcutDetails,appProperties,md5Checksum)"
        url = (
            self.drive_base
            + "/files?"
            + urllib.parse.urlencode({"q": q, "fields": fields, "pageSize": 100})
        )
        status, _h, resp = http_request("GET", url, headers=self._auth_headers())
        if status != 200:
            raise ColdStoreError(f"files.list for dated backup failed (HTTP {status})")
        payload = _drive_parse_object(resp, "dated backup lookup")
        rows = _drive_files(payload, "dated backup lookup")
        if len(rows) > 1 or payload.get("nextPageToken"):
            raise ColdStoreError("dated backup name is ambiguous")
        if not rows:
            return None
        entry = rows[0]
        if (
            entry.get("name") != name
            or entry.get("parents") != [folder_id]
            or entry.get("trashed") is not False
        ):
            raise ColdStoreError("dated backup lookup returned a foreign file")
        return entry

    def _backup_file_metadata(self, file_id: str) -> dict | None:
        if not re.fullmatch(r"[A-Za-z0-9_-]+", file_id):
            raise ColdStoreError("invalid backup file id")
        fields = "id,name,size,mimeType,parents,trashed,shortcutDetails,appProperties,md5Checksum"
        url = (
            self.drive_base
            + f"/files/{file_id}?"
            + urllib.parse.urlencode({"fields": fields})
        )
        status, _h, resp = http_request("GET", url, headers=self._auth_headers())
        if status == 404:
            return None
        if status != 200:
            raise ColdStoreError(f"dated backup metadata failed (HTTP {status})")
        result = _drive_parse_object(resp, "dated backup metadata")
        if result.get("id") != file_id:
            raise ColdStoreError("dated backup metadata returned a foreign file")
        return result

    def _backup_freshness_record(self, key: str) -> dict | None:
        conn = self.db()
        try:
            row = conn.execute(
                "SELECT value FROM meta WHERE key = ?", (key,)
            ).fetchone()
            if row is None:
                return None
            try:
                record = json.loads(row["value"])
            except (TypeError, ValueError):
                return None
            return record if isinstance(record, dict) else None
        finally:
            conn.close()

    def _reference_anchor(
        self, folder_id: str, previous: dict, payload_sha256: str, payload_bytes: int
    ) -> tuple[dict, dict] | None:
        """A prior verified point must resolve to a live, canonical physical backup."""
        if (
            previous.get("last_payload_sha256") != payload_sha256
            or previous.get("last_payload_bytes") != payload_bytes
            or not isinstance(previous.get("last_name"), str)
        ):
            return None
        prior = self._backup_file_by_name(folder_id, previous["last_name"])
        if prior is None:
            return None
        target_id = self._backup_shortcut_id(prior, "prior backup")
        if target_id is None:
            target = prior
        else:
            target = self._backup_file_metadata(target_id)
            if target is None:
                return None
            self._validate_backup_target("turso", folder_id, prior, target)
        props = target.get("appProperties")
        if not isinstance(props, dict) or props.get("cold_store_anchor_v") != "1":
            return None
        if props.get("payload_sha256") != payload_sha256 or props.get(
            "payload_size"
        ) != str(payload_bytes):
            return None
        sha = props.get("compressed_sha256", "")
        md5 = props.get("compressed_md5", "")
        size = _drive_size(target.get("size"), "physical backup anchor")
        if (
            not isinstance(sha, str)
            or re.fullmatch(r"[0-9a-f]{64}", sha) is None
            or not isinstance(md5, str)
            or re.fullmatch(r"[0-9a-f]{32}", md5) is None
            or props.get("compressed_size") != str(size)
            or target.get("md5Checksum") != md5
            or target.get("parents") != [folder_id]
            or target.get("trashed") is not False
            or target.get("mimeType", "").startswith("application/vnd.google-apps.")
            or previous.get("last_compressed_bytes") != size
        ):
            return None
        return target, {
            "cold_store_ref_v": "1",
            "target_sha256": sha,
            "target_md5": md5,
            "target_size": str(size),
        }

    def _create_verified_reference(
        self, folder_id: str, name: str, target: dict, props: dict
    ) -> str:
        body = {
            "name": name,
            "mimeType": DRIVE_SHORTCUT_MIME,
            "parents": [folder_id],
            "shortcutDetails": {"targetId": target["id"]},
            "appProperties": props,
        }
        url = self.drive_base + "/files?" + urllib.parse.urlencode({"fields": "id"})
        status, _h, resp = http_request(
            "POST",
            url,
            headers=self._auth_headers({"Content-Type": "application/json"}),
            data=json.dumps(body).encode(),
        )
        if status not in (200, 201):
            raise ColdStoreError(
                f"dated backup reference creation failed (HTTP {status})"
            )
        file_id = _drive_required_string(
            _drive_parse_object(resp, "reference creation"), "id", "reference creation"
        )
        alias = self._backup_file_metadata(file_id)
        if (
            alias is None
            or alias.get("name") != name
            or alias.get("parents") != [folder_id]
            or alias.get("mimeType") != DRIVE_SHORTCUT_MIME
        ):
            # An uncertain response is not permission to trash any other file.
            raise ColdStoreError("new dated reference identity could not be verified")
        try:
            latest = self._backup_file_metadata(target["id"])
            if latest is None or alias.get("appProperties") != props:
                raise ColdStoreError("new dated reference metadata changed")
            self._validate_backup_target("turso", folder_id, alias, latest)
        except ColdStoreError:
            # Only the positively identified newly created logical reference
            # may be removed. Never trash its physical target.
            status, _h, _resp = http_request(
                "PATCH",
                self.drive_base + f"/files/{file_id}",
                headers=self._auth_headers({"Content-Type": "application/json"}),
                data=json.dumps({"trashed": True}).encode(),
            )
            if status != 200:
                raise ColdStoreError("new invalid dated reference could not be trashed")
            raise
        return file_id

    def _put_backup_locked(
        self, db_name: str, file: str, *, reuse_unchanged: bool = False
    ) -> dict:
        """Upload one DB dump, unbundled, into db-backups/<db>/ (DESIGN section 5).

        The Drive name is dated (<db>-<YYYYMMDDTHHMMSSZ>-<basename>) so a
        folder listing is already a chronological catalogue. Retention
        (30 daily / 12 weekly / 12 monthly, trash-not-delete) is enforced
        separately by `prune-backups`.
        """
        if db_name not in BACKUP_DBS:
            raise ColdStoreError(
                f"unknown backup db {db_name!r} — expected one of {', '.join(BACKUP_DBS)}"
            )
        src = Path(file)
        if not src.is_file():
            raise ColdStoreError(f"not a file: {src}")
        size = src.stat().st_size
        compressed_sha = sha256_file(src) if reuse_unchanged else None
        payload_sha256, payload_bytes = measure_backup_payload(src)
        source = backup_source_from_filename(db_name, src.name)
        meta_key = f"{BACKUP_FRESHNESS_META_PREFIX}{db_name}:{source}"
        folder_id = None
        props = None
        now_dt = datetime.now(timezone.utc)
        stamp = now_dt.strftime("%Y%m%dT%H%M%SZ")
        uploaded_at = now_dt.isoformat().replace("+00:00", "Z")
        name = f"{db_name}-{stamp}-{src.name}"
        if reuse_unchanged:
            if sha256_file(src) != compressed_sha or src.stat().st_size != size:
                raise ColdStoreError("backup changed during identity measurement")
            compressed_md5 = md5_file(src)
            props = {
                "cold_store_anchor_v": "1",
                "payload_sha256": payload_sha256,
                "payload_size": str(payload_bytes),
                "compressed_sha256": compressed_sha,
                "compressed_md5": compressed_md5,
                "compressed_size": str(size),
            }
            folder_id = self._folder_id(f"db-backups/{db_name}")
            if self._backup_file_by_name(folder_id, name) is not None:
                raise ColdStoreError("dated backup already exists; refuse duplicate")
            previous = self._backup_freshness_record(meta_key)
            anchor = None
            if previous is not None and payload_bytes > 0:
                anchor = self._reference_anchor(
                    folder_id, previous, payload_sha256, payload_bytes
                )
            if (
                anchor is not None
                and re.sub(r"^turso-\d{8}T\d{6}Z-", "", anchor[0]["name"]) == src.name
            ):
                target, reference_props = anchor
                # Check the local payload again before recording the dated point.
                if sha256_file(src) != compressed_sha:
                    raise ColdStoreError("backup changed before reference creation")
                freshness = update_reference_freshness_record(
                    previous,
                    family=db_name,
                    source=source,
                    backup_name=name,
                    verified_at=uploaded_at,
                    payload_bytes=payload_bytes,
                    payload_sha256=payload_sha256,
                )
                file_id = self._create_verified_reference(
                    folder_id, name, target, reference_props
                )
                conn = self.db()
                try:
                    with conn:
                        conn.execute(
                            "INSERT INTO meta (key, value) VALUES (?, ?)"
                            " ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                            (
                                meta_key,
                                json.dumps(
                                    freshness, separators=(",", ":"), sort_keys=True
                                ),
                            ),
                        )
                finally:
                    conn.close()
                return {
                    "db": db_name,
                    "name": name,
                    "drive_file_id": file_id,
                    "bytes": int(reference_props["target_size"]),
                    "uploaded_bytes": 0,
                    "reference": True,
                    "source": source,
                    "payload_sha256": payload_sha256,
                    "payload_bytes": payload_bytes,
                    "unchanged_streak": freshness["unchanged_streak"],
                }
        conn = self.db()
        try:
            self._check_upload_limits(conn, size, f"put-backup {db_name}")
        finally:
            conn.close()
        if folder_id is None:
            folder_id = self._folder_id(f"db-backups/{db_name}")
        if props is None:
            file_id = self._resumable_upload(src, name, folder_id)
        else:
            file_id = self._resumable_upload(src, name, folder_id, app_properties=props)

        def verification_failed(message: str) -> ColdStoreError:
            # An uploaded-but-unverified file must not be left live in
            # Drive unaccounted: _upload_accounting() derives budgets from
            # the ledger and prune_backups() later meets unledgered files
            # as phantom backups. Trash the artifact (retention's own
            # removal mechanism) before refusing the backup; if the trash
            # itself fails, say so in the error so the orphan is findable.
            status, _h, _resp = http_request(
                "PATCH",
                self.drive_base + f"/files/{file_id}",
                headers=self._auth_headers({"Content-Type": "application/json"}),
                data=json.dumps({"trashed": True}).encode(),
            )
            if status != 200:
                message += (
                    f"; ALSO failed to trash the unverified upload "
                    f"(HTTP {status}) - file {file_id} remains in Drive "
                    f"unledgered"
                )
            return ColdStoreError(message)

        status, _h, resp = http_request(
            "GET",
            self.drive_base
            + f"/files/{file_id}?"
            + urllib.parse.urlencode({"fields": "id,md5Checksum,size"}),
            headers=self._auth_headers(),
        )
        if status != 200:
            raise verification_failed(
                f"files.get after backup upload failed (HTTP {status})"
            )
        try:
            info = json.loads(resp)
            drive_md5 = info["md5Checksum"]
            drive_size = int(info["size"])
        except (KeyError, TypeError, ValueError) as exc:
            raise verification_failed(
                "files.get after backup upload returned invalid metadata"
            ) from exc
        if drive_md5 != md5_file(src) or drive_size != size:
            raise verification_failed(
                "verification mismatch: Drive reports size/md5 that differ from "
                "the local backup — backup NOT ledgered"
            )
        if props is not None and (
            info.get("appProperties") != props
            or sha256_file(src) != compressed_sha
            or drive_md5 != props["compressed_md5"]
        ):
            raise verification_failed(
                "backup anchor identity or source changed during upload"
            )
        conn = self.db()
        with conn:
            self.ledger_add(conn, "upload", size, "backup-upload", name)
            prev_row = conn.execute(
                "SELECT value FROM meta WHERE key = ?", (meta_key,)
            ).fetchone()
            prev_rec = None
            if prev_row is not None:
                try:
                    prev_rec = json.loads(prev_row["value"])
                except (TypeError, ValueError):
                    prev_rec = None
            freshness = update_freshness_record(
                prev_rec,
                family=db_name,
                source=source,
                backup_name=name,
                uploaded_at=uploaded_at,
                compressed_bytes=size,
                payload_bytes=payload_bytes,
                payload_sha256=payload_sha256,
            )
            conn.execute(
                "INSERT INTO meta (key, value) VALUES (?, ?)"
                " ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                (
                    meta_key,
                    json.dumps(freshness, separators=(",", ":"), sort_keys=True),
                ),
            )
        conn.close()
        return {
            "db": db_name,
            "name": name,
            "drive_file_id": file_id,
            "bytes": size,
            "source": source,
            "payload_sha256": payload_sha256,
            "payload_bytes": payload_bytes,
            "unchanged_streak": freshness["unchanged_streak"],
        }

    @staticmethod
    def _backup_shortcut_id(entry: dict, what: str) -> str | None:
        if entry.get("mimeType") != DRIVE_SHORTCUT_MIME:
            return None
        details = entry.get("shortcutDetails")
        if not isinstance(details, dict):
            raise ColdStoreError(f"{what}: invalid shortcut details")
        target = _drive_required_string(details, "targetId", what)
        if not re.fullmatch(r"[A-Za-z0-9_-]+", target):
            raise ColdStoreError(f"{what}: invalid shortcut target id")
        if target == entry["id"]:
            raise ColdStoreError(f"{what}: self-referencing shortcut")
        return target

    @classmethod
    def _validate_backup_target(
        cls, db: str, folder_id: str, alias: dict, target: dict
    ) -> int:
        # Only same-source, same-folder, physical dated Turso backups are
        # supported. Never follow a shortcut chain or a foreign Drive folder.
        what = "backup shortcut target"
        name = _drive_required_string(target, "name", what)
        logical = _drive_required_string(alias, "name", what)
        prefix = re.escape(db) + r"-\d{8}T\d{6}Z-(.+)"
        a = re.fullmatch(prefix, logical)
        b = re.fullmatch(prefix, name)
        logical_stamp = cls._parse_backup_stamp(db, logical)
        target_stamp = cls._parse_backup_stamp(db, name)
        target_mime = _drive_required_string(target, "mimeType", what)
        if (
            db != "turso"
            or target.get("id") != cls._backup_shortcut_id(alias, what)
            or alias.get("parents") != [folder_id]
            or target.get("parents") != [folder_id]
            or target.get("trashed") is not False
            or target_mime.startswith("application/vnd.google-apps.")
            or logical_stamp is None
            or target_stamp is None
            or target_stamp > logical_stamp
            or not a
            or not b
            or a[1] != b[1]
        ):
            raise ColdStoreError(f"{what}: not a live same-source physical backup")
        size = _drive_size(target.get("size"), what)
        props = alias.get("appProperties")
        if not isinstance(props, dict) or props.get("cold_store_ref_v") != "1":
            raise ColdStoreError(f"{what}: missing pinned content identity")
        md5 = _drive_required_string(props, "target_md5", what)
        sha256 = _drive_required_string(props, "target_sha256", what)
        if (
            not re.fullmatch(r"[0-9a-f]{32}", md5)
            or not re.fullmatch(r"[0-9a-f]{64}", sha256)
            or _drive_size(props.get("target_size"), what) != size
            or target.get("md5Checksum") != md5
        ):
            raise ColdStoreError(f"{what}: pinned content metadata mismatch")
        return size

    def list_backups(self, db_name: str | None = None) -> list[dict]:
        if db_name is not None and db_name not in READ_BACKUP_DBS:
            raise ColdStoreError(
                f"unknown backup db {db_name!r} — expected one of {', '.join(READ_BACKUP_DBS)}"
            )
        dbs = [db_name] if db_name else self._readable_backup_dbs()
        out = []
        for db in dbs:
            if db in LEGACY_BACKUP_DBS:
                folder_id = self._legacy_backup_folder_id(db)
                if not folder_id:
                    continue
            else:
                folder_id = self._folder_id(f"db-backups/{db}")
            q = f"'{folder_id}' in parents and trashed = false"
            page_token = None
            seen_tokens = set()
            pages = 0
            db_files = []
            while True:
                pages += 1
                if (
                    pages > LIST_MAX_PAGES
                    or len(out) + len(db_files) > LIST_MAX_RESULTS
                ):
                    raise ColdStoreError(
                        f"files.list for backups of db {db} exceeded the listing "
                        f"bound ({LIST_MAX_PAGES} pages / {LIST_MAX_RESULTS} results) "
                        "without the listing terminating (#6602)"
                    )
                params = {
                    "q": q,
                    "fields": "nextPageToken,files(id,name,size,createdTime,mimeType,parents,trashed,shortcutDetails,appProperties,md5Checksum)",
                    "orderBy": "createdTime desc",
                    "pageSize": 1000,
                }
                if page_token is not None:
                    params["pageToken"] = page_token
                url = self.drive_base + "/files?" + urllib.parse.urlencode(params)
                status, _h, resp = http_request(
                    "GET", url, headers=self._auth_headers()
                )
                if status != 200:
                    raise ColdStoreError(
                        f"files.list for backups failed (HTTP {status})"
                    )
                what = f"files.list for backups of db {db}"
                page = _drive_parse_object(resp, what)
                db_files.extend(_drive_files(page, what))
                if len(out) + len(db_files) > LIST_MAX_RESULTS:
                    raise ColdStoreError(
                        f"files.list for backups of db {db} exceeded the listing bound"
                    )
                next_page_token = _drive_optional_string(
                    page, "nextPageToken", what, None
                )
                if not next_page_token:
                    break
                if next_page_token in seen_tokens:
                    raise ColdStoreError(
                        "files.list for backups repeated nextPageToken"
                    )
                seen_tokens.add(next_page_token)
                page_token = next_page_token
            by_id = {f["id"]: f for f in db_files}
            if len(by_id) != len(db_files):
                raise ColdStoreError("files.list for backups repeated a file id")
            for i, f in enumerate(db_files):
                what = f"files.list for backups of db {db}: files[{i}]"
                target_id = self._backup_shortcut_id(f, what)
                if target_id is not None:
                    target = by_id.get(target_id)
                    if target is None:
                        raise ColdStoreError(
                            "backup shortcut target missing from its folder"
                        )
                    size = self._validate_backup_target(db, folder_id, f, target)
                else:
                    size = _drive_size(f.get("size"), f"{what}.size")
                row = {
                    "db": db,
                    "id": f["id"],
                    "name": f["name"],
                    "size": size,
                    "created_time": _drive_optional_string(f, "createdTime", what, ""),
                }
                if target_id is not None:
                    row["target_id"] = target_id
                out.append(row)
        # Drive was asked for createdTime desc; sort again so the merged
        # multi-db listing is deterministic even if a backend ignores it.
        out.sort(key=lambda r: r["created_time"], reverse=True)
        return out

    # ------------------------------------------------- backup retention
    @staticmethod
    def _parse_backup_stamp(db_name: str, name: str) -> datetime | None:
        """Timestamp embedded in a dated backup name, or None if the name
        does not follow <db>-<YYYYMMDDTHHMMSSZ>-<basename> for this db."""
        m = re.fullmatch(re.escape(db_name) + r"-(\d{8}T\d{6}Z)-.+", name)
        if not m:
            return None
        try:
            return datetime.strptime(m.group(1), "%Y%m%dT%H%M%SZ").replace(
                tzinfo=timezone.utc
            )
        except ValueError:
            return None

    @staticmethod
    def _retention_plan(files: list[dict]) -> tuple[list[dict], list[dict], list[dict]]:
        """Split one db's backup listing into (keep, prune, unparseable).

        `files` are list_backups rows for a single db, each with a parsed
        `stamp` (datetime) or None. The keep set is the union of: the
        newest backup of each of the last 30 distinct calendar days
        present, the newest of each of the last 12 distinct ISO weeks
        present, and the newest of each of the last 12 distinct calendar
        months present — "present" and "newest" are read off the file set
        itself (filename timestamps, newest-first), never the wall clock,
        so the plan is a pure function of the folder contents. Kept rows
        gain a `reasons` list (daily/weekly/monthly); pruned rows are the
        parseable remainder (reason: excess); unparseable names are never
        pruned, only reported.
        """
        parseable = [f for f in files if f["stamp"] is not None]
        unparseable = [f for f in files if f["stamp"] is None]
        parseable.sort(key=lambda f: (f["stamp"], f["name"]), reverse=True)

        def newest_per(keyfn, limit):
            seen: dict = {}
            for f in parseable:
                key = keyfn(f["stamp"])
                if key not in seen and len(seen) < limit:
                    seen[key] = f
            return seen.values()

        reasons: dict[str, set] = {}

        def mark(kept, reason):
            for f in kept:
                reasons.setdefault(f["id"], set()).add(reason)

        mark(newest_per(lambda ts: ts.date(), 30), "daily")
        mark(newest_per(lambda ts: ts.isocalendar()[:2], 12), "weekly")
        mark(newest_per(lambda ts: (ts.year, ts.month), 12), "monthly")
        keep, prune = [], []
        for f in parseable:
            if f["id"] in reasons:
                keep.append({**f, "reasons": sorted(reasons[f["id"]])})
            else:
                prune.append({**f, "reasons": ["excess"]})
        return keep, prune, unparseable

    @classmethod
    def _per_source_retention_plan(
        cls, db_name: str, files: list[dict]
    ) -> tuple[list[dict], list[dict], list[dict]]:
        """_retention_plan applied separately to each source database in
        a family folder (PER_SOURCE_RETENTION_DBS). The source is the
        part of <db>-<YYYYMMDDTHHMMSSZ>-<source> after the stamp; every
        source keeps its own 30 daily / 12 weekly / 12 monthly set.
        Unparseable names are never pruned, only reported."""
        groups: dict[str, list[dict]] = {}
        unparseable = []
        for f in files:
            m = re.fullmatch(re.escape(db_name) + r"-\d{8}T\d{6}Z-(.+)", f["name"])
            if f["stamp"] is None or not m:
                unparseable.append(f)
                continue
            groups.setdefault(m.group(1), []).append(f)
        keep, prune = [], []
        for group in groups.values():
            k, p, _u = cls._retention_plan(group)
            keep.extend(k)
            prune.extend(p)

        def order(f):
            return (f["stamp"], f["name"])

        keep.sort(key=order, reverse=True)
        prune.sort(key=order, reverse=True)
        return keep, prune, unparseable

    def prune_backups(
        self, db_name: str | None = None, apply: bool = False
    ) -> list[dict]:
        with self._backup_lock():
            return self._prune_backups_locked(db_name, apply)

    def _prune_backups_locked(
        self, db_name: str | None = None, apply: bool = False
    ) -> list[dict]:
        """Enforce backup retention (DESIGN section 5): 30 daily /
        12 weekly / 12 monthly, trash-not-delete.

        Dry-run by default: compute and return the plan without touching
        Drive. With apply=True, each prune candidate is trashed via
        files.update {trashed: true} (never permanently deleted) and one
        transfer_ledger row per file is written (direction 'trash',
        kind 'backup-prune', ref = filename).
        """
        if db_name is not None and db_name not in READ_BACKUP_DBS:
            raise ColdStoreError(
                f"unknown backup db {db_name!r} — expected one of {', '.join(READ_BACKUP_DBS)}"
            )
        dbs = [db_name] if db_name else self._readable_backup_dbs()
        plans = []
        for db in dbs:
            rows = self.list_backups(db)
            for r in rows:
                r["stamp"] = self._parse_backup_stamp(db, r["name"])
            if db in PER_SOURCE_RETENTION_DBS:
                keep, prune, unparseable = self._per_source_retention_plan(db, rows)
            else:
                keep, prune, unparseable = self._retention_plan(rows)
            # Conservative protection: even a shortcut slated for trash
            # may still exist if an apply step fails. Keep all its targets
            # this run; a later clean listing can reconsider unreferenced files.
            referenced = {r["target_id"] for r in rows if "target_id" in r}
            protected = [r for r in prune if r["id"] in referenced]
            prune = [r for r in prune if r["id"] not in referenced]
            keep.extend({**r, "reasons": ["referenced"]} for r in protected)
            plans.append(
                {
                    "db": db,
                    "keep": keep,
                    "prune": prune,
                    "unparseable": unparseable,
                    "applied": apply,
                }
            )
        if apply:
            conn = self.db()
            try:
                for plan in plans:
                    for f in plan["prune"]:
                        status, _h, _resp = http_request(
                            "PATCH",
                            self.drive_base + f"/files/{f['id']}",
                            headers=self._auth_headers(
                                {"Content-Type": "application/json"}
                            ),
                            data=json.dumps({"trashed": True}).encode(),
                        )
                        if status != 200:
                            raise ColdStoreError(
                                f"trash failed for backup {f['name']} (HTTP {status})"
                            )
                        # Per-file commit boundary (#2550): the trash
                        # has already happened in Drive, so this file's
                        # ledger row commits in its own transaction
                        # before the next candidate is attempted. A
                        # mid-run failure can then no longer roll back
                        # rows for files that really were trashed
                        # (trashed files are invisible to list_backups,
                        # so a rolled-back row could never be rewritten
                        # by a retry).
                        with conn:
                            # A reference's restore size describes the target, not
                            # physical bytes freed when only its shortcut is trashed.
                            reference = "target_id" in f
                            self.ledger_add(
                                conn,
                                "trash",
                                0 if reference else f["size"],
                                "backup-reference-prune"
                                if reference
                                else "backup-prune",
                                f["name"],
                            )
            finally:
                conn.close()
        for plan in plans:
            for f in plan["keep"] + plan["prune"]:
                del f["stamp"]
            for f in plan["unparseable"]:
                del f["stamp"]
        return plans

    def get_backup(self, db_name: str, name: str, out_path: str) -> dict:
        """Download one backup file, in full, by its exact Drive name."""
        if db_name not in READ_BACKUP_DBS:
            raise ColdStoreError(
                f"unknown backup db {db_name!r} — expected one of {', '.join(READ_BACKUP_DBS)}"
            )
        if "'" in name:
            raise ColdStoreError("backup name must not contain a single quote")
        if db_name in LEGACY_BACKUP_DBS:
            folder_id = self._legacy_backup_folder_id(db_name)
            if not folder_id:
                raise ColdStoreError(f"no {db_name} backups on this install")
        else:
            folder_id = self._folder_id(f"db-backups/{db_name}")
        q = f"'{folder_id}' in parents and name = '{name}' and trashed = false"
        url = (
            self.drive_base
            + "/files?"
            + urllib.parse.urlencode(
                {
                    "q": q,
                    "fields": "files(id,name,size,mimeType,parents,shortcutDetails,appProperties)",
                }
            )
        )
        status, _h, resp = http_request("GET", url, headers=self._auth_headers())
        if status != 200:
            raise ColdStoreError(f"files.list for get-backup failed (HTTP {status})")
        what = "files.list for get-backup"
        files = _drive_files(_drive_parse_object(resp, what), what)
        if not files:
            raise ColdStoreError(f"backup not found: {db_name}/{name}")
        if len(files) != 1:
            raise ColdStoreError("backup name is ambiguous")
        entry = files[0]
        file_id = entry["id"]
        target_id = self._backup_shortcut_id(entry, what)
        expected_md5 = None
        expected_sha256 = None
        if target_id is not None:
            status, _h, detail = http_request(
                "GET",
                self.drive_base
                + f"/files/{target_id}?"
                + urllib.parse.urlencode(
                    {"fields": "id,name,size,parents,trashed,mimeType,md5Checksum"}
                ),
                headers=self._auth_headers(),
            )
            if status != 200:
                raise ColdStoreError(
                    f"backup shortcut target metadata failed (HTTP {status})"
                )
            target = _drive_parse_object(detail, "backup shortcut target")
            expected_size = self._validate_backup_target(
                db_name, folder_id, entry, target
            )
            expected_md5 = _drive_required_string(
                target, "md5Checksum", "backup shortcut target"
            )
            if not re.fullmatch(r"[0-9a-f]{32}", expected_md5):
                raise ColdStoreError("backup shortcut target invalid md5Checksum")
            expected_sha256 = entry["appProperties"]["target_sha256"]
            file_id = target_id
        else:
            _drive_size(entry.get("size"), what)
        status, _h, resp = http_request(
            "GET",
            self.drive_base + f"/files/{file_id}?alt=media",
            headers=self._auth_headers(),
        )
        if status != 200:
            raise ColdStoreError(f"backup download failed (HTTP {status})")
        if expected_md5 is not None and (
            len(resp) != expected_size
            or hashlib.md5(resp).hexdigest() != expected_md5
            or hashlib.sha256(resp).hexdigest() != expected_sha256
        ):
            raise ColdStoreError(
                "backup shortcut target download verification mismatch"
            )
        Path(out_path).write_bytes(resp)
        digest = hashlib.sha256(resp).hexdigest()
        return {
            "db": db_name,
            "name": name,
            "drive_file_id": file_id,
            "out": out_path,
            "bytes": len(resp),
            "sha256": digest,
        }

    # --------------------------------------------------------- manifest sync
    def _d1_endpoint(self) -> tuple[str, str]:
        """Resolve (bearer token, query URL) for the D1 manifest database.

        The token comes from the environment only; account/database IDs
        fall back env -> state.json -> the cold-store defaults.
        """
        token = os.environ.get("CLOUDFLARE_API_TOKEN")
        if not token:
            raise ColdStoreError(
                "CLOUDFLARE_API_TOKEN is not set — materialize it from "
                "Bitwarden into the environment first (it is never stored)"
            )
        state = self.load_state()
        account_id = (
            os.environ.get("COLD_STORE_CF_ACCOUNT_ID")
            or state.get("cf_account_id")
            or DEFAULT_CF_ACCOUNT_ID
        )
        database_id = (
            os.environ.get("COLD_STORE_CF_D1_DATABASE_ID")
            or state.get("cf_d1_database_id")
            or DEFAULT_CF_D1_DATABASE_ID
        )
        url = f"{self.d1_base}/accounts/{account_id}/d1/database/{database_id}/query"
        return token, url

    def _d1_select(self, sql: str) -> list[dict]:
        """Run one read query against D1 and return its result rows."""
        token, url = self._d1_endpoint()
        status, _h, resp = http_request(
            "POST",
            url,
            headers={
                "Authorization": f"Bearer {token}",
                "Content-Type": "application/json",
            },
            data=json.dumps({"sql": sql}).encode(),
        )
        if status != 200:
            raise ColdStoreError(
                f"D1 query failed (HTTP {status}): {d1_error_message(resp)}"
            )
        payload = _d1_parse_payload(resp, "D1 query returned an unexpected shape")
        if not payload.get("success", True):
            raise ColdStoreError(
                f"D1 query rejected: "
                f"{_d1_first_error_message(payload) or 'unknown error'}"
            )
        result = payload.get("result") or [{}]
        first = result[0] if isinstance(result, list) else result
        if not isinstance(first, dict):
            raise ColdStoreError(
                f"D1 query returned a non-object result entry ({type(first).__name__})"
            )
        return first.get("results") or []

    @staticmethod
    def _table_shape(conn, table: str) -> tuple[list[str], list[str]]:
        rows = conn.execute(f"PRAGMA table_info({table})").fetchall()
        cols = [r["name"] for r in rows]
        pk = [
            r["name"]
            for r in sorted((r for r in rows if r["pk"]), key=lambda r: r["pk"])
        ]
        return cols, pk

    @staticmethod
    def _upsert_sql(table: str, cols: list[str], pk: list[str], nrows: int) -> str:
        one_group = "(" + ", ".join("?" for _ in cols) + ")"
        groups = ", ".join(one_group for _ in range(nrows))
        updates = [c for c in cols if c not in pk]
        if updates:
            assignments = ", ".join(f"{c}=excluded.{c}" for c in updates)
            # SQLite IS NOT treats NULL -> NULL as unchanged but catches
            # transitions in either direction. Qualify the stored row.
            changed = " OR ".join(f"{table}.{c} IS NOT excluded.{c}" for c in updates)
            action = f"DO UPDATE SET {assignments} WHERE {changed}"
        else:
            action = "DO NOTHING"
        return (
            f"INSERT INTO {table} ({', '.join(cols)}) VALUES {groups} "
            f"ON CONFLICT({', '.join(pk)}) {action}"
        )

    def build_sync_statements(self) -> tuple[list[dict], dict]:
        """Read the local manifest and build batched D1 upsert statements.

        Returns (statements, per-table {"rows": n, "statements": m}). Each
        table's batch is sized by d1_sync_batch_rows(len(cols)) so a
        statement's bound parameters (rows x columns) stay within
        D1_SYNC_PARAM_BUDGET, under D1's per-query limit. Every statement
        is an idempotent upsert keyed by the table's primary key from
        schema.sql, so a re-sync is a handful of HTTP calls.
        """
        conn = self.db()
        statements: list[dict] = []
        counts: dict[str, dict] = {}
        for table in MANIFEST_TABLES:
            cols, pk = self._table_shape(conn, table)
            order = ", ".join(pk) if pk else cols[0]
            rows = conn.execute(
                f"SELECT {', '.join(cols)} FROM {table} ORDER BY {order}"
            ).fetchall()
            batch_rows = d1_sync_batch_rows(len(cols))
            table_statements = 0
            for i in range(0, len(rows), batch_rows):
                chunk = rows[i : i + batch_rows]
                params: list = []
                for row in chunk:
                    params.extend(row[c] for c in cols)
                statements.append(
                    {
                        "table": table,
                        "sql": self._upsert_sql(table, cols, pk, len(chunk)),
                        "params": params,
                        "rows": len(chunk),
                    }
                )
                table_statements += 1
            counts[table] = {"rows": len(rows), "statements": table_statements}
        conn.close()
        return statements, counts

    def sync_manifest(self, dry_run: bool = False) -> dict:
        statements, counts = self.build_sync_statements()
        total = {
            "tables": counts,
            "rows": sum(c["rows"] for c in counts.values()),
            "statements": len(statements),
            "dry_run": dry_run,
        }
        if dry_run:
            return total
        token, url = self._d1_endpoint()
        retries = 0
        for table in counts.values():
            table["changes"] = 0
        for stmt in statements:
            status, resp, used = self._d1_sync_post(token, url, stmt)
            retries += used
            if status != 200:
                raise ColdStoreError(
                    f"D1 sync failed (HTTP {status}) on table {stmt['table']}: "
                    f"{d1_error_message(resp)} — statements already sent are "
                    "idempotent upserts, re-run to resume"
                )
            payload = _d1_parse_payload(
                resp, f"D1 sync failed on table {stmt['table']}"
            )
            if not payload.get("success", True):
                raise ColdStoreError(
                    f"D1 sync rejected a {stmt['table']} statement: "
                    f"{_d1_first_error_message(payload) or 'unknown error'}"
                )
            result = payload.get("result")
            entry = (
                result[0] if isinstance(result, list) and len(result) == 1 else result
            )
            meta = entry.get("meta") if isinstance(entry, dict) else None
            changes = meta.get("changes") if isinstance(meta, dict) else None
            table = counts[stmt["table"]]
            if type(changes) is not int or not 0 <= changes <= stmt["rows"]:
                # Rows sent are not a substitute for confirmed changes.
                table["changes"] = None
            elif table["changes"] is not None:
                table["changes"] += changes
        total["changes"] = (
            sum(c["changes"] for c in counts.values())
            if all(c["changes"] is not None for c in counts.values())
            else None
        )
        total["retries"] = retries
        return total

    def _d1_retry_delay(self, headers: dict, attempt: int) -> float:
        """Seconds to wait before retry number `attempt` (1-based)."""
        retry_after = None
        for key, value in (headers or {}).items():
            if key.lower() == "retry-after":
                try:
                    retry_after = float(value)
                except (TypeError, ValueError):
                    retry_after = None
                break
        if retry_after is not None and retry_after >= 0:
            return min(retry_after, D1_SYNC_BACKOFF_CAP_SECONDS)
        return min(self.d1_backoff_seconds * attempt, D1_SYNC_BACKOFF_CAP_SECONDS)

    def _d1_sync_post(self, token: str, url: str, stmt: dict):
        """POST one sync statement, retrying D1's load-shedding answers.

        Returns (status, body, retries used). A 429 or 503 is retried up
        to D1_SYNC_ATTEMPTS times in all; any other status, or the last
        throttled answer, goes back to the caller unchanged.
        """
        data = json.dumps({"sql": stmt["sql"], "params": stmt["params"]}).encode()
        headers = {
            "Authorization": f"Bearer {token}",
            "Content-Type": "application/json",
        }
        attempt = 1
        while True:
            status, resp_headers, resp = http_request(
                "POST", url, headers=headers, data=data
            )
            if status not in D1_SYNC_RETRY_STATUSES or attempt >= D1_SYNC_ATTEMPTS:
                return status, resp, attempt - 1
            time.sleep(self._d1_retry_delay(resp_headers, attempt))
            attempt += 1

    # ------------------------------------------------------------- backup-d1
    @staticmethod
    def _sql_literal(value) -> str:
        """Render one D1 JSON value as a deterministic SQL literal:
        NULL bare, numbers bare, strings single-quoted with '' escaping."""
        if value is None:
            return "NULL"
        if isinstance(value, bool):
            return "1" if value else "0"
        if isinstance(value, int):
            return str(value)
        if isinstance(value, float):
            return repr(value)
        return "'" + str(value).replace("'", "''") + "'"

    def render_d1_export(self) -> tuple[str, list[str], int]:
        """Export the whole D1 manifest database as deterministic SQL text.

        User tables are enumerated via sqlite_master (sqlite_% and _cf_%
        excluded), columns via pragma_table_info, rows in rowid order.
        Returns (sql_text, table_names, total_rows).
        """
        tables = [
            r["name"]
            for r in self._d1_select(
                "SELECT name FROM sqlite_master WHERE type='table'"
                " AND name NOT LIKE 'sqlite_%' AND name NOT LIKE '_cf_%'"
                " ORDER BY name"
            )
        ]
        lines = [
            "-- cold-store-manifest D1 export (via REST query API)",
            f"-- tables: {', '.join(tables)}",
        ]
        total = 0
        for t in tables:
            cols = [
                r["name"]
                for r in self._d1_select(f"SELECT name FROM pragma_table_info('{t}')")
            ]
            rows = self._d1_select(f'SELECT * FROM "{t}" ORDER BY rowid')
            for row in rows:
                vals = ", ".join(self._sql_literal(row[c]) for c in cols)
                lines.append(f'INSERT INTO "{t}" ({", ".join(cols)}) VALUES ({vals});')
            total += len(rows)
        return "\n".join(lines) + "\n", tables, total

    def backup_d1(self) -> dict:
        """Export the D1 cold-store-manifest database and file it as a
        d1 backup (DESIGN section 5), via the put-backup machinery."""
        text, tables, total = self.render_d1_export()
        staging = self.home / "staging"
        staging.mkdir(parents=True, exist_ok=True)
        path = staging / "cold-store-manifest-export.sql"
        path.write_text(text)
        result = self.put_backup("d1", str(path))
        result["tables"] = tables
        result["rows"] = total
        return result

    # ------------------------------------------------------------------- s3
    @staticmethod
    def _r2_credentials() -> tuple[str, str]:
        access = os.environ.get("R2_ACCESS_KEY_ID")
        secret = os.environ.get("R2_SECRET_ACCESS_KEY")
        if not access or not secret:
            raise ColdStoreError(
                "R2_ACCESS_KEY_ID / R2_SECRET_ACCESS_KEY are not set — "
                "materialize them from Bitwarden (cloudflare.r2-backups-*) "
                "into the environment first (they are never stored)"
            )
        return access, secret

    def _s3_signed_headers(self, method: str, path: str, query: str) -> dict:
        """SigV4 headers for one R2 request (payload is always empty:
        the client only lists, downloads and deletes)."""
        access, secret = self._r2_credentials()
        host = urllib.parse.urlparse(self.s3_base).netloc
        now = datetime.now(timezone.utc)
        amz_date = now.strftime("%Y%m%dT%H%M%SZ")
        date_stamp = now.strftime("%Y%m%d")
        payload_hash = hashlib.sha256(b"").hexdigest()
        signed = "host;x-amz-content-sha256;x-amz-date"
        canonical_headers = (
            f"host:{host}\nx-amz-content-sha256:{payload_hash}\nx-amz-date:{amz_date}\n"
        )
        canonical_request = "\n".join(
            [method, path, query, canonical_headers, signed, payload_hash]
        )
        scope = f"{date_stamp}/{R2_SIGNING_REGION}/s3/aws4_request"
        string_to_sign = "\n".join(
            [
                "AWS4-HMAC-SHA256",
                amz_date,
                scope,
                hashlib.sha256(canonical_request.encode()).hexdigest(),
            ]
        )

        def _hmac(key, msg):
            return hmac.new(key, msg.encode(), hashlib.sha256).digest()

        k_signing = _hmac(
            _hmac(
                _hmac(_hmac(("AWS4" + secret).encode(), date_stamp), R2_SIGNING_REGION),
                "s3",
            ),
            "aws4_request",
        )
        signature = hmac.new(
            k_signing, string_to_sign.encode(), hashlib.sha256
        ).hexdigest()
        return {
            "Authorization": (
                f"AWS4-HMAC-SHA256 Credential={access}/{scope}, "
                f"SignedHeaders={signed}, Signature={signature}"
            ),
            "x-amz-content-sha256": payload_hash,
            "x-amz-date": amz_date,
        }

    def _s3_request(self, method, bucket, key=None, query=None, curl_fallback=True):
        """One signed S3 request; returns (status, headers, body).

        Transport failures — the response truncated mid-body
        (IncompleteRead), the peer dropping or resetting the
        connection (RemoteDisconnected / ConnectionResetError,
        including the URLError form http_request converts to
        ColdStoreError), or a garbled status line (BadStatusLine) —
        retry the WHOLE request, up to S3_TRANSPORT_ATTEMPTS attempts
        with a small backoff (self.s3_backoff_seconds x attempt,
        capped). LIST, GET and DELETE are all idempotent, so a blind
        retry is safe; the retry lives only in this S3 layer, never in
        http_request itself. The request is re-signed per attempt
        (SigV4 timestamps go stale; a fresh signature costs nothing).

        If every urllib attempt fails at the transport level and the
        method is GET, make exactly ONE curl attempt for the same URL
        (_s3_request_via_curl) before giving up: on a hostile-proxy
        night every urllib retry can truncate at a different offset
        (seen live 2026-10-28, when an R2 filing died at its LIST),
        while curl is immune. The curl response returns through the
        same (status, headers, body) shape, so callers' status
        handling (_s3_check) sees an HTTP error from curl exactly as
        it would from urllib. Non-GET methods get no fallback.
        s3_get_object passes curl_fallback=False: object downloads
        keep their dedicated byte-count-verified fallback
        (_s3_get_via_curl) instead of this unverified one.

        If every attempt fails, raise a ColdStoreError naming the
        operation and bucket instead of leaking a raw http.client
        traceback; when the curl fallback was attempted and also
        failed, the message says so.
        """
        path = "/" + urllib.parse.quote(bucket, safe="")
        if key is not None:
            path += "/" + urllib.parse.quote(key, safe="/")
        canonical_query = urllib.parse.urlencode(
            sorted((query or {}).items()), quote_via=urllib.parse.quote
        )
        url = self.s3_base + path
        if canonical_query:
            url += "?" + canonical_query
        what = f"{method} {bucket}" + (f"/{key}" if key is not None else "")
        problem: Exception | None = None
        for attempt in range(1, S3_TRANSPORT_ATTEMPTS + 1):
            headers = self._s3_signed_headers(method, path, canonical_query)
            try:
                return http_request(method, url, headers=headers)
            except (*S3_TRANSPORT_ERRORS, ColdStoreError) as e:
                problem = e
                if attempt < S3_TRANSPORT_ATTEMPTS:
                    delay = min(
                        self.s3_backoff_seconds * attempt,
                        S3_TRANSPORT_BACKOFF_CAP_SECONDS,
                    )
                    if delay > 0:
                        time.sleep(delay)
        if method == "GET" and curl_fallback:
            try:
                return self._s3_request_via_curl(url)
            except ColdStoreError as curl_problem:
                raise ColdStoreError(
                    f"S3 {what} failed after {S3_TRANSPORT_ATTEMPTS} attempts: "
                    f"transport error ({type(problem).__name__}: {problem}); "
                    f"curl fallback also failed: {curl_problem}"
                ) from None
        raise ColdStoreError(
            f"S3 {what} failed after {S3_TRANSPORT_ATTEMPTS} attempts: "
            f"transport error ({type(problem).__name__}: {problem})"
        )

    def _s3_request_via_curl(self, url: str):
        """One curl attempt at a GET-class _s3_request URL, in the
        same (status, headers, body) shape a urllib response has, so
        the caller's _s3_check treats an HTTP error status from curl
        exactly as it would from urllib. Headers are not captured
        (the GET-class callers — listings — read none); errors are
        the _curl_fetch_status ColdStoreErrors, already scrubbed."""
        access, secret = self._r2_credentials()
        status, body = self._curl_fetch_status(url, access, secret)
        return status, {}, body

    @staticmethod
    def _s3_check(status: int, body: bytes, what: str) -> None:
        if status >= 300:
            raise ColdStoreError(
                f"S3 {what} failed (HTTP {status}): {s3_error_message(body)}"
            )

    def s3_list_objects(self, bucket: str) -> list[dict]:
        """Every object in the bucket, following ListObjectsV2
        continuation tokens until the listing is complete.

        Progress guard: a truncated page must hand back a usable,
        advancing NextContinuationToken. A missing/empty token would
        re-request page 1 (the token only joins the query when truthy)
        and a repeated token re-requests the same page — both loop
        forever, appending duplicates. Raise instead, naming the
        bucket, so the caller sees a stuck endpoint, not a hang."""
        out: list[dict] = []
        pages = 0
        token = None
        while True:
            pages += 1
            if pages > LIST_MAX_PAGES or len(out) > LIST_MAX_RESULTS:
                raise ColdStoreError(
                    f"list of {bucket} exceeded the listing bound "
                    f"({LIST_MAX_PAGES} pages / {LIST_MAX_RESULTS} results) "
                    "without the listing terminating (#6602)"
                )
            query = {"list-type": "2"}
            if token:
                query["continuation-token"] = token
            status, _h, resp = self._s3_request("GET", bucket, query=query)
            self._s3_check(status, resp, f"list of {bucket}")
            page, truncated, next_token = _parse_s3_list_page(resp)
            out.extend(page)
            if not truncated:
                return out
            if not next_token or next_token == token:
                defect = "a missing or empty" if not next_token else "a non-advancing"
                raise ColdStoreError(
                    f"list of {bucket}: truncated page returned {defect} "
                    "NextContinuationToken; aborting instead of "
                    "re-requesting the same page forever"
                )
            token = next_token

    def s3_get_object(
        self, bucket: str, key: str, expected_size: int | None = None
    ) -> bytes:
        """Download one object, verifying the received byte count
        against Content-Length. A truncated body — seen live through
        this sandbox's egress proxy, where urllib surfaces it as an
        http.client.IncompleteRead (an HTTPException) or a short read —
        retries the whole GET, up to S3_GET_ATTEMPTS attempts.

        If urllib ultimately cannot deliver the object whole, fall
        back to ONE curl attempt (_s3_get_via_curl): small responses
        truncate intermittently and retries absorb them, but
        multi-megabyte responses truncate systematically through this
        proxy (every attempt cut at the same byte count), while curl
        is immune. `expected_size`, when the caller knows it (e.g. from
        the listing), is the byte count the curl body is verified
        against.
        """
        problem = "no attempt made"
        for _attempt in range(S3_GET_ATTEMPTS):
            try:
                # curl_fallback=False: downloads keep the dedicated
                # byte-count-verified curl fallback below rather than
                # _s3_request's unverified GET fallback.
                status, headers, resp = self._s3_request(
                    "GET", bucket, key=key, curl_fallback=False
                )
            except (http.client.HTTPException, ColdStoreError) as e:
                problem = str(e)
                continue
            self._s3_check(status, resp, f"GET {bucket}/{key}")
            expected = _header_value(headers, "Content-Length")
            if expected is not None and len(resp) != int(expected):
                problem = f"truncated body: got {len(resp)} of {expected} bytes"
                continue
            return resp
        try:
            return self._s3_get_via_curl(bucket, key, expected_size=expected_size)
        except ColdStoreError as e:
            raise ColdStoreError(
                f"S3 GET {bucket}/{key} failed after {S3_GET_ATTEMPTS} "
                f"urllib attempts ({problem}); {e}"
            ) from None

    def _s3_get_via_curl(
        self, bucket: str, key: str, expected_size: int | None = None
    ) -> bytes:
        """One curl download of one object, byte-count verified.

        The expected size is the caller's when given, else a urllib
        HEAD's Content-Length (HEAD has no body for the proxy to
        truncate). A body whose length cannot be established is not
        accepted: an unverifiable download is exactly what this path
        exists to avoid. Errors are detail-only — the caller
        (s3_get_object) names the operation, bucket and key.
        """
        access, secret = self._r2_credentials()
        if expected_size is None:
            try:
                status, headers, _body = self._s3_request("HEAD", bucket, key=key)
                if status == 200:
                    length = _header_value(headers, "Content-Length")
                    if length is not None:
                        expected_size = int(length)
            except ColdStoreError:
                pass  # no size from HEAD either; handled below
        if expected_size is None:
            raise ColdStoreError(
                "curl fallback could not determine the object's size "
                "(no caller size, no HEAD Content-Length); refusing "
                "an unverifiable download"
            )
        path = "/" + urllib.parse.quote(bucket, safe="")
        path += "/" + urllib.parse.quote(key, safe="/")
        body = self._curl_fetch(self.s3_base + path, access, secret)
        if len(body) != expected_size:
            raise ColdStoreError(
                f"curl fallback delivered {len(body)} of {expected_size} "
                "bytes (truncated)"
            )
        return body

    @staticmethod
    def _curl_config(access: str, secret: str) -> bytes:
        """The curl config carrying the credentials, fed to curl on
        stdin (--config -) by every curl call below: credentials
        never travel in argv — the local process list must not see
        them (the --user argv form was issue #983, the pattern
        #948/#970 removed from push-fleet-feed.sh) — and never on
        disk. They are scrubbed from every error the curl layer
        raises, and nothing in it is logged."""
        return (
            'user = "'
            + f"{access}:{secret}".replace("\\", "\\\\").replace('"', '\\"')
            + '"\n'
        ).encode()

    def _curl_spawn(self, argv: list, access: str, secret: str):
        """Run curl once (it does its own SigV4 signing via
        --aws-sigv4 and reads the proxy from the environment itself).
        A missing binary or a timeout is a ColdStoreError here; the
        exit code is the caller's to interpret."""
        try:
            return subprocess.run(
                argv,
                input=self._curl_config(access, secret),
                capture_output=True,
                timeout=S3_CURL_TIMEOUT_SECONDS,
            )
        except FileNotFoundError:
            raise ColdStoreError(
                f"curl binary not found (looked for {self.curl!r}) — "
                "the S3 curl fallback needs curl on PATH"
            ) from None
        except subprocess.TimeoutExpired:
            raise ColdStoreError(
                f"curl fallback timed out after {S3_CURL_TIMEOUT_SECONDS}s"
            ) from None

    @staticmethod
    def _curl_failure(proc, access: str, secret: str) -> ColdStoreError:
        detail = _scrub_secrets(
            proc.stderr.decode("utf-8", "replace").strip()[:200], access, secret
        )
        return ColdStoreError(
            f"curl fallback failed (exit {proc.returncode}): "
            f"{detail or 'no error output'}"
        )

    def _curl_fetch(self, url: str, access: str, secret: str) -> bytes:
        """GET `url` with curl and return the body; --fail makes any
        HTTP error status a curl failure, so a return is always a
        2xx body. Used by the object-download fallback, whose caller
        byte-count-verifies the result."""
        argv = [
            self.curl,
            "-sS",
            "--fail",
            "--aws-sigv4",
            "aws:amz:auto:s3",
            "--config",
            "-",
            url,
        ]
        proc = self._curl_spawn(argv, access, secret)
        if proc.returncode != 0:
            raise self._curl_failure(proc, access, secret)
        return proc.stdout

    # Appended to curl's stdout by --write-out so _curl_fetch_status
    # can split body from status unambiguously, whatever the body
    # itself ends with.
    _CURL_STATUS_TRAILER = "\n<<<coldstore-http-status:"

    def _curl_fetch_status(self, url: str, access: str, secret: str):
        """GET `url` with curl and return (status, body). No --fail:
        an HTTP error status is a normal result here, so the caller
        (_s3_request, via _s3_request_via_curl) can run it through
        the same _s3_check handling as a urllib response. A curl
        transport failure (nonzero exit — e.g. exit 18 when even curl
        gets a truncated transfer) raises like _curl_fetch."""
        argv = [
            self.curl,
            "-sS",
            "--aws-sigv4",
            "aws:amz:auto:s3",
            "--config",
            "-",
            "--write-out",
            self._CURL_STATUS_TRAILER + "%{http_code}>>>",
            url,
        ]
        proc = self._curl_spawn(argv, access, secret)
        if proc.returncode != 0:
            raise self._curl_failure(proc, access, secret)
        body, marker, tail = proc.stdout.rpartition(self._CURL_STATUS_TRAILER.encode())
        status_text = tail.decode("ascii", "replace")
        if not marker or not re.fullmatch(r"\d{3}>>>", status_text):
            raise ColdStoreError(
                "curl fallback returned an unparseable response "
                "(no HTTP status trailer)"
            )
        return int(status_text[:3]), body

    def s3_delete_object(self, bucket: str, key: str) -> None:
        status, _h, resp = self._s3_request("DELETE", bucket, key=key)
        self._s3_check(status, resp, f"DELETE {bucket}/{key}")

    # --------------------------------------------------------------- eviction
    def _object_cold_verified(self, conn, obj_hash: str):
        """(manifest state or None, member of a verified bundle?) —
        the two manifest facts every eviction decision rests on."""
        row = conn.execute(
            "SELECT state FROM objects WHERE hash = ?", (obj_hash,)
        ).fetchone()
        if row is None:
            return None, False
        member = conn.execute(
            "SELECT 1 AS x FROM members m JOIN bundles b"
            " ON b.bundle_id = m.bundle_id"
            " WHERE m.object_hash = ? AND b.state = 'verified' LIMIT 1",
            (obj_hash,),
        ).fetchone()
        return row["state"], member is not None

    def evict_scan(
        self,
        bucket: str = DEFAULT_R2_BUCKET,
        min_age_days: int = 14,
        keep_newest: int = 3,
    ) -> list[dict]:
        """One verdict per R2 object (manifest.json excluded): may it
        be evicted from R2 because the cold store already holds it?

        An object is 'evictable' only if ALL hold: (a) its content hash
        is known (content-addressed key), (b) the manifest has it
        'cold' in a verified bundle, (c) its LastModified is at least
        min_age_days old, (d) it is not among the keep_newest newest
        objects in the bucket. Anything else gets the first failing
        reason, checked in this order: hash-unknown / not-in-manifest /
        bundle-unverified / too-young / kept-newest. (Age is checked
        before position: a young object always has one of the newest
        LastModified stamps, so position-first would mask the age
        verdict entirely.) The scan never deletes.
        """
        if min_age_days < 0:
            raise ColdStoreError(
                f"min_age_days must be >= 0 (got {min_age_days}): a negative"
                " age floor silently disables the eviction age gate"
            )
        if keep_newest < 0:
            raise ColdStoreError(f"keep_newest must be >= 0 (got {keep_newest})")
        epoch = datetime.min.replace(tzinfo=timezone.utc)
        objects = [
            o
            for o in self.s3_list_objects(bucket)
            if o["key"].rsplit("/", 1)[-1] != "manifest.json"
        ]
        newest_first = sorted(
            objects,
            key=lambda o: (o["last_modified"] or epoch, o["key"]),
            reverse=True,
        )
        protected = {o["key"] for o in newest_first[:keep_newest]}
        now = datetime.now(timezone.utc)
        min_age = timedelta(days=min_age_days)
        conn = self.db()
        scan = []
        for obj in newest_first:
            entry = {**obj, "hash": content_hash_from_key(obj["key"])}
            if entry["hash"] is None:
                entry["verdict"] = "hash-unknown"
            else:
                state, verified = self._object_cold_verified(conn, entry["hash"])
                if state != "cold":
                    entry["verdict"] = "not-in-manifest"
                    entry["detail"] = (
                        "no manifest row"
                        if state is None
                        else f"manifest state is {state!r}, not 'cold'"
                    )
                elif not verified:
                    entry["verdict"] = "bundle-unverified"
                elif (
                    obj["last_modified"] is None or now - obj["last_modified"] < min_age
                ):
                    entry["verdict"] = "too-young"
                elif obj["key"] in protected:
                    entry["verdict"] = "kept-newest"
                else:
                    entry["verdict"] = "evictable"
            scan.append(entry)
        conn.close()
        return scan

    def evict_apply(self, bucket: str, scan: list[dict]) -> list[dict]:
        """Delete a scan's evictable objects from R2, one by one.

        Each candidate is RE-VERIFIED against the manifest at deletion
        time (state 'cold' in a verified bundle) — the scan may be
        stale, and nothing is ever deleted on a stale verdict. After a
        successful DELETE, the object's manifest state becomes
        'evicted' and one ledger row is written (direction 'trash',
        kind 'evict', ref = R2 key). One object's failure is recorded
        in its outcome and does not abort the rest.
        """
        outcomes = []
        conn = self.db()
        for entry in scan:
            if entry["verdict"] != "evictable":
                continue
            key = entry["key"]
            try:
                state, verified = self._object_cold_verified(conn, entry["hash"])
                if state != "cold" or not verified:
                    outcomes.append(
                        {
                            "key": key,
                            "outcome": "skipped",
                            "detail": "re-verify failed at deletion time "
                            f"(state={state!r}, verified bundle={verified})",
                        }
                    )
                    continue
                self.s3_delete_object(bucket, key)
                with conn:
                    conn.execute(
                        "UPDATE objects SET state='evicted' WHERE hash=?",
                        (entry["hash"],),
                    )
                    self.ledger_add(conn, "trash", entry["size"], "evict", key)
                outcomes.append({"key": key, "outcome": "evicted", "detail": ""})
            except ColdStoreError as e:
                outcomes.append({"key": key, "outcome": "failed", "detail": str(e)})
        conn.close()
        return outcomes

    # ---------------------------------------------------------------- status
    def backup_health_data(
        self,
        *,
        db_name: str | None = None,
        now: datetime | None = None,
        max_unchanged_runs: int = 7,
        max_unchanged_days: float = 7.0,
        min_size_ratio: float = 0.5,
        max_age_hours: float = 36.0,
        static_dbs: frozenset[str] = frozenset(),
    ) -> dict:
        conn = self.db()
        try:
            rows = conn.execute(
                "SELECT key, value FROM meta WHERE key LIKE ?",
                (f"{BACKUP_FRESHNESS_META_PREFIX}%",),
            ).fetchall()
        finally:
            conn.close()
        records: list[dict] = []
        for row in rows:
            try:
                rec = json.loads(row["value"])
            except (TypeError, ValueError):
                continue
            if not isinstance(rec, dict):
                continue
            if db_name is not None and rec.get("family") != db_name:
                continue
            records.append(rec)
        return evaluate_backup_health(
            records,
            now=now or datetime.now(timezone.utc),
            max_unchanged_runs=max_unchanged_runs,
            max_unchanged_days=max_unchanged_days,
            min_size_ratio=min_size_ratio,
            max_age_hours=max_age_hours,
            static_dbs=static_dbs,
        )

    def status_data(self) -> dict:
        conn = self.db()
        objects_total = conn.execute("SELECT count(*) n FROM objects").fetchone()["n"]
        objects_cold = conn.execute(
            "SELECT count(*) n FROM objects WHERE state='cold'"
        ).fetchone()["n"]
        bundles_total = conn.execute("SELECT count(*) n FROM bundles").fetchone()["n"]
        bundles_verified = conn.execute(
            "SELECT count(*) n FROM bundles WHERE state='verified'"
        ).fetchone()["n"]
        acct = self._upload_accounting(conn)
        cold_bytes = acct["cold_bytes"]
        backup_bytes = acct["backup_bytes"]
        up_24h = acct["uploads_24h_bytes"]
        down_24h = conn.execute(
            "SELECT coalesce(sum(bytes),0) n FROM transfer_ledger"
            " WHERE direction='download' AND ts >= datetime('now','-1 day')"
        ).fetchone()["n"]
        conn.close()
        hard_stop = acct["daily_upload_hard_stop_bytes"]
        budget = acct["project_budget_bytes"]
        health = self.backup_health_data()
        return {
            "objects_total": objects_total,
            "objects_cold": objects_cold,
            "bundles_total": bundles_total,
            "bundles_verified": bundles_verified,
            "cold_bytes": cold_bytes,
            "backup_bytes": backup_bytes,
            "uploads_24h_bytes": up_24h,
            "downloads_24h_bytes": down_24h,
            "daily_upload_hard_stop_bytes": hard_stop,
            "hard_stop_ok": up_24h < hard_stop,
            "project_budget_bytes": budget,
            "within_budget": cold_bytes + backup_bytes <= budget if budget else True,
            "backup_freshness": {
                "total": health["total"],
                "healthy_count": health["healthy_count"],
                "anomaly_count": health["anomaly_count"],
                "healthy": health["healthy"],
            },
        }


def home_from_env() -> Path:
    return Path(
        os.environ.get("COLD_STORE_HOME", Path.home() / ".config" / "cold-store")
    )


def build_store(args) -> ColdStore:
    home = Path(args.home) if getattr(args, "home", None) else home_from_env()
    return ColdStore(home)


def _human(n: int) -> str:
    return f"{n} bytes ({n / 1e9:.2f} GB)"


def _print_evict_scan(scan: list[dict]) -> None:
    counts: dict[str, int] = {}
    for entry in scan:
        counts[entry["verdict"]] = counts.get(entry["verdict"], 0) + 1
        stamp = (
            entry["last_modified"].strftime("%Y-%m-%dT%H:%M:%SZ")
            if entry["last_modified"]
            else "unknown-time"
        )
        line = (
            f"{entry['key']}: {entry['verdict']} "
            f"({_human(entry['size'])}, last modified {stamp})"
        )
        if entry.get("detail"):
            line += f" — {entry['detail']}"
        print(line)
    summary = ", ".join(f"{k} {v}" for k, v in sorted(counts.items()))
    print(f"summary: {len(scan)} object(s) scanned: {summary or 'none'}")


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(
        prog="cold-store",
        description=__doc__.splitlines()[0],
        allow_abbrev=False,
    )
    parser.add_argument(
        "--home",
        help="cold-store home (default: $COLD_STORE_HOME or ~/.config/cold-store)",
    )
    sub = parser.add_subparsers(dest="cmd", required=True)
    sub.add_parser(
        "init", help="create the cold-store home, credential template and manifest DB"
    )
    sub.add_parser("auth-url", help="print the OAuth consent URL for the manual grant")
    p_exchange = sub.add_parser(
        "auth-exchange", help="exchange a grant code and store the refresh token"
    )
    p_exchange.add_argument("--code", required=True)
    sub.add_parser("ensure-folders", help="create/find the app-owned Drive folder tree")
    p_pack = sub.add_parser(
        "pack", help="pack files into a local bundle and record it in the manifest"
    )
    p_pack.add_argument("files", nargs="+")
    p_upload = sub.add_parser(
        "upload", help="resumable-upload a bundle, verify it, mark it verified"
    )
    p_upload.add_argument("bundle", help="bundle id (b_...) or path to the .csb file")
    p_fetch = sub.add_parser(
        "fetch", help="range-download, decompress and verify one object"
    )
    p_fetch.add_argument("hash")
    p_fetch.add_argument("out_path")
    sub.add_parser(
        "status",
        help="manifest counts, cold bytes, last-24h transfers, hard-stop check",
    )
    p_put_backup = sub.add_parser(
        "put-backup", help="upload one DB dump, unbundled, into db-backups/<db>/"
    )
    p_put_backup.add_argument("db", choices=BACKUP_DBS)
    p_put_backup.add_argument("file")
    p_put_backup.add_argument(
        "--reuse-unchanged",
        action="store_true",
        help="opt-in Turso dated references; requires one shared local writer/pruner manifest",
    )
    p_list_backups = sub.add_parser(
        "list-backups", help="list DB backups in Drive, newest first"
    )
    p_list_backups.add_argument("--db", choices=READ_BACKUP_DBS, default=None)
    p_sync = sub.add_parser(
        "sync-manifest",
        help="push the local manifest to the D1 cold-store-manifest database (idempotent upserts)",
    )
    p_sync.add_argument(
        "--dry-run",
        action="store_true",
        help="print statement counts only; contact nothing",
    )
    p_prune = sub.add_parser(
        "prune-backups",
        help="enforce backup retention (30 daily / 12 weekly / 12 monthly, trash-not-delete); dry-run unless --apply",
    )
    p_prune.add_argument("--db", choices=READ_BACKUP_DBS, default=None)
    p_prune.add_argument(
        "--apply",
        action="store_true",
        help="actually trash the prune candidates (default: print the plan only)",
    )
    p_get_backup = sub.add_parser(
        "get-backup", help="download one backup file in full by its exact name"
    )
    p_get_backup.add_argument("db", choices=READ_BACKUP_DBS)
    p_get_backup.add_argument("name")
    p_get_backup.add_argument("out_path")
    sub.add_parser(
        "backup-d1",
        help="export the D1 cold-store-manifest database and file it as a d1 backup",
    )
    p_health = sub.add_parser(
        "backup-health",
        help="check backup payload freshness for empty, sparse-collapse, frozen, and overdue anomalies",
    )
    p_health.add_argument("--db", choices=READ_BACKUP_DBS, default=None)
    p_health.add_argument(
        "--archive-dir",
        default=None,
        help="scan local dated backup archives offline instead of reading manifest meta",
    )
    p_health.add_argument("--max-unchanged-runs", type=int, default=7)
    p_health.add_argument("--max-unchanged-days", type=float, default=7.0)
    p_health.add_argument("--min-size-ratio", type=float, default=0.5)
    p_health.add_argument("--max-age-hours", type=float, default=36.0)
    p_health.add_argument(
        "--static-db",
        action="append",
        default=[],
        help="source DB or family:source exempted from frozen-payload detection (repeatable)",
    )
    p_health.add_argument("--json", action="store_true", help="emit JSON report")
    p_evict_scan = sub.add_parser(
        "evict-scan",
        help="dry-run: verdict per R2 object — evictable only if cold in a verified bundle, old enough, and not among the newest kept (never deletes)",
    )
    p_evict_scan.add_argument("--bucket", default=DEFAULT_R2_BUCKET)
    p_evict_scan.add_argument("--min-age-days", type=int, default=14)
    p_evict_scan.add_argument("--keep-newest", type=int, default=3)
    p_evict = sub.add_parser(
        "evict",
        help="delete evictable objects from R2 (requires --apply; each is re-verified against the manifest at deletion time)",
    )
    p_evict.add_argument("--bucket", default=DEFAULT_R2_BUCKET)
    p_evict.add_argument("--min-age-days", type=int, default=14)
    p_evict.add_argument("--keep-newest", type=int, default=3)
    p_evict.add_argument(
        "--apply",
        action="store_true",
        help="actually delete (without it, prints the scan and exits non-zero)",
    )
    args = parser.parse_args(argv)
    if args.cmd == "backup-health":
        if args.max_unchanged_runs < 1:
            print("usage error: --max-unchanged-runs must be >= 1", file=sys.stderr)
            return 2
        if args.max_unchanged_days <= 0:
            print("usage error: --max-unchanged-days must be > 0", file=sys.stderr)
            return 2
        if not (0.0 < args.min_size_ratio <= 1.0):
            print("usage error: --min-size-ratio must be in (0, 1]", file=sys.stderr)
            return 2
        if args.max_age_hours <= 0:
            print("usage error: --max-age-hours must be > 0", file=sys.stderr)
            return 2
    store = build_store(args)
    try:
        if args.cmd == "init":
            result = store.init()
            print(f"cold-store home: {result['home']}")
            for item in result["created"]:
                print(f"  ensured: {item}")
            print(
                "fill credentials.json from Bitwarden (mode 600; never commit it), then:"
            )
            print("  cold-store auth-url   # open, grant, copy the code")
            print("  cold-store auth-exchange --code <code>")
        elif args.cmd == "auth-url":
            print(store.auth_url())
        elif args.cmd == "auth-exchange":
            result = store.auth_exchange(args.code)
            print(
                f"refresh token stored in {store.credentials_path} (expires_in={result['expires_in']})"
            )
        elif args.cmd == "ensure-folders":
            folders = store.ensure_folders()
            keys = (
                ("root",) + SUBFOLDERS + tuple(f"db-backups/{db}" for db in BACKUP_DBS)
            )
            for key in keys:
                print(f"{key}: {folders[key]}")
        elif args.cmd == "pack":
            result = store.pack(args.files)
            print(
                f"bundle {result['bundle_id']}: {_human(result['bytes'])}, {result['members']} member(s)"
            )
            print(f"  at {result['path']}")
        elif args.cmd == "upload":
            result = store.upload(args.bundle)
            print(
                f"bundle {result['bundle_id']}: verified in Drive as {result.get('drive_file_id')}"
            )
        elif args.cmd == "fetch":
            result = store.fetch(args.hash, args.out_path)
            print(
                f"{result['hash'][:16]}... -> {result['out']}: {_human(result['bytes'])} (bundle {result['bundle_id']})"
            )
        elif args.cmd == "status":
            d = store.status_data()
            print(f"objects: {d['objects_total']} total, {d['objects_cold']} cold")
            print(
                f"bundles: {d['bundles_total']} total, {d['bundles_verified']} verified"
            )
            print(
                f"cold bytes in Drive: {_human(d['cold_bytes'])}"
                f" + backup bytes {_human(d['backup_bytes'])}"
                f" of budget {_human(d['project_budget_bytes'])}"
                f" ({'within' if d['within_budget'] else 'OVER'} budget)"
            )
            print(
                f"last 24h: uploads {_human(d['uploads_24h_bytes'])}, downloads {_human(d['downloads_24h_bytes'])}"
            )
            print(
                f"daily upload hard stop: {_human(d['daily_upload_hard_stop_bytes'])} — "
                f"{'OK' if d['hard_stop_ok'] else 'EXCEEDED'}"
            )
            bf = d.get("backup_freshness") or {}
            if bf.get("total", 0) > 0:
                word = "anomaly" if bf["anomaly_count"] == 1 else "anomalies"
                print(
                    f"backup freshness: {bf['total']} tracked "
                    f"({bf['healthy_count']} ok, {bf['anomaly_count']} {word})"
                )
        elif args.cmd == "backup-health":
            static_dbs = frozenset(args.static_db)
            if args.archive_dir:
                records = scan_backup_archive_dir(
                    Path(args.archive_dir), family=args.db or "turso"
                )
                report = evaluate_backup_health(
                    records,
                    now=datetime.now(timezone.utc),
                    max_unchanged_runs=args.max_unchanged_runs,
                    max_unchanged_days=args.max_unchanged_days,
                    min_size_ratio=args.min_size_ratio,
                    max_age_hours=args.max_age_hours,
                    static_dbs=static_dbs,
                )
            else:
                report = store.backup_health_data(
                    db_name=args.db,
                    now=datetime.now(timezone.utc),
                    max_unchanged_runs=args.max_unchanged_runs,
                    max_unchanged_days=args.max_unchanged_days,
                    min_size_ratio=args.min_size_ratio,
                    max_age_hours=args.max_age_hours,
                    static_dbs=static_dbs,
                )
            if args.json:
                print(json.dumps(report, indent=2, sort_keys=True))
            else:
                print(
                    f"backup health: {report['total']} source(s), "
                    f"{report['healthy_count']} ok, {report['anomaly_count']} anomaly(ies)"
                )
                for s in report["sources"]:
                    status = "OK" if s["healthy"] else ",".join(s["issues"])
                    print(
                        f"  {s['family']}:{s['source']}: {status} "
                        f"(payload={s['last_payload_bytes']}B, streak={s['unchanged_streak']}, "
                        f"days={s['unchanged_days']})"
                    )
            return 0 if report["healthy"] else 1
        elif args.cmd == "put-backup":
            result = (
                store.put_backup(args.db, args.file, reuse_unchanged=True)
                if args.reuse_unchanged
                else store.put_backup(args.db, args.file)
            )
            if result.get("reference"):
                print(
                    f"backup {result['name']}: {_human(result['bytes'])} restore size, "
                    f"verified dated reference in Drive as {result['drive_file_id']} (0 uploaded bytes)"
                )
            else:
                print(
                    f"backup {result['name']}: {_human(result['bytes'])}, "
                    f"uploaded to Drive as {result['drive_file_id']}"
                )
        elif args.cmd == "list-backups":
            rows = store.list_backups(args.db)
            if not rows:
                print("no backups found")
            for r in rows:
                print(
                    f"{r['created_time']}  {r['db']:<8} {_human(r['size']):>24}  "
                    f"{r['name']}  ({r['id']})"
                )
        elif args.cmd == "sync-manifest":
            result = store.sync_manifest(dry_run=args.dry_run)
            for table in MANIFEST_TABLES:
                c = result["tables"][table]
                print(f"{table}: {c['rows']} row(s) in {c['statements']} statement(s)")
            verb = "would send" if result["dry_run"] else "sent"
            print(
                f"total: {verb} {result['statements']} statement(s), "
                f"{result['rows']} row(s)"
            )
            if not result["dry_run"]:
                changes = result["changes"]
                value = "not reported by D1" if changes is None else str(changes)
                print(f"total: manifest rows inserted or updated: {value}")
        elif args.cmd == "prune-backups":
            plans = store.prune_backups(args.db, apply=args.apply)
            for plan in plans:
                mode = "applied" if plan["applied"] else "dry-run"
                print(
                    f"{plan['db']}: keep {len(plan['keep'])}, "
                    f"prune {len(plan['prune'])}, "
                    f"skipped-unparseable {len(plan['unparseable'])} ({mode})"
                )
                for f in plan["keep"]:
                    print(f"  keep   {f['name']} [{', '.join(f['reasons'])}]")
                for f in plan["prune"]:
                    verb = "trashed" if plan["applied"] else "prune "
                    print(f"  {verb} {f['name']} [excess]")
                for f in plan["unparseable"]:
                    print(f"  skip   {f['name']} [unparseable]")
        elif args.cmd == "get-backup":
            result = store.get_backup(args.db, args.name, args.out_path)
            print(
                f"backup {result['db']}/{result['name']} -> {result['out']}: "
                f"{_human(result['bytes'])}, sha256 {result['sha256']}"
            )
        elif args.cmd == "backup-d1":
            result = store.backup_d1()
            print(
                f"backup {result['name']}: {_human(result['bytes'])}, "
                f"uploaded to Drive as {result['drive_file_id']} "
                f"({result['rows']} row(s) across {len(result['tables'])} table(s))"
            )
        elif args.cmd == "evict-scan":
            scan = store.evict_scan(args.bucket, args.min_age_days, args.keep_newest)
            _print_evict_scan(scan)
        elif args.cmd == "evict":
            scan = store.evict_scan(args.bucket, args.min_age_days, args.keep_newest)
            _print_evict_scan(scan)
            if not args.apply:
                raise ColdStoreError(
                    "evict deletes objects from R2 — the scan above is a "
                    "dry run; re-run with --apply to delete the evictable "
                    "objects"
                )
            outcomes = store.evict_apply(args.bucket, scan)
            for o in outcomes:
                line = f"{o['outcome']}: {o['key']}"
                if o["detail"]:
                    line += f" — {o['detail']}"
                print(line)
            done = sum(1 for o in outcomes if o["outcome"] == "evicted")
            print(
                f"evict: {done} object(s) evicted, {len(outcomes) - done} not evicted"
            )
    except ColdStoreError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
