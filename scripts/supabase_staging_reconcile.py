#!/usr/bin/env python3
"""Supabase backup staging reconciliation core (#3860).

The staging prefix (`pg/muse-dev/staging/`) leaked incomplete
multipart uploads: a failed upload was retried under a new key and
the failed upload was never aborted, and one completed staging
object was left unaccounted — in neither the manifest nor the
final hash-named objects, so possibly the only copy of that export.

This is the pure decision core for reconciling staging against the
manifest. It never deletes anything itself; it classifies:

- ``abort_uploads``: incomplete multipart uploads older than the
  grace window. Younger uploads may still be in flight and are
  left alone.
- ``stranded_objects``: completed staging objects whose sha256 is
  in neither the manifest nor the final objects. These may be the
  only copy of an export: report them, never remove them here.
- ``accounted_objects``: staging objects whose sha256 is already
  in the manifest or final objects; safe for the caller to remove.

Validation is fail-closed: a malformed listing (missing hash,
duplicate key, naive timestamp) is an error, never a licence to
abort or remove. In particular a staging object without a sha256
cannot be proven accounted, so it classifies as stranded.

CLI: ``supabase_staging_reconcile.py listing.json [--grace-hours 24]``
where the JSON object carries ``manifest_sha256`` (list),
``final_sha256`` (list), ``staging_objects`` (list of
``{"key", "sha256"}``), ``incomplete_uploads`` (list of
``{"key", "upload_id", "initiated_at"}``) and ``now`` (ISO-8601).
The plan prints as JSON; exit 1 when anything needs action
(abort or stranded), else 0.
"""

from __future__ import annotations

import argparse
import json
import math
import re
import sys
from datetime import datetime, timedelta, timezone

SHA256 = re.compile(r"[0-9a-f]{64}")
DEFAULT_GRACE_HOURS = 24.0


def _hash_set(values, label):
    if not isinstance(values, list):
        raise ValueError(f"{label} must be a list of sha256 strings")
    out = set()
    for value in values:
        if not isinstance(value, str) or not SHA256.fullmatch(value):
            raise ValueError(f"{label} entry is not a sha256: {value!r}")
        out.add(value)
    return out


def _timestamp(value, label):
    if not isinstance(value, str):
        raise ValueError(f"{label} must be an ISO-8601 timestamp string")
    try:
        parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError as exc:
        raise ValueError(f"{label} is not ISO-8601: {value!r}") from exc
    if parsed.tzinfo is None:
        raise ValueError(f"{label} must carry a timezone: {value!r}")
    return parsed.astimezone(timezone.utc)


def reconcile(payload, grace_hours=DEFAULT_GRACE_HOURS):
    """Classify staging state; return the action plan as a dict."""
    if not isinstance(payload, dict):
        raise ValueError("listing must be a JSON object")
    if isinstance(grace_hours, bool) or not isinstance(grace_hours, (int, float)):
        raise ValueError("grace_hours must be numeric")
    if not math.isfinite(grace_hours) or not 0 <= grace_hours <= 24 * 366:
        # NaN/inf or an absurd grace window would silently classify
        # every incomplete upload as in-flight forever: the leak
        # this reconciles would never be aborted. Fail closed.
        raise ValueError("grace_hours must be finite and within a year")
    known = _hash_set(payload.get("manifest_sha256"), "manifest_sha256")
    known |= _hash_set(payload.get("final_sha256"), "final_sha256")
    now = _timestamp(payload.get("now"), "now")
    cutoff = now - timedelta(hours=float(grace_hours))

    staging = payload.get("staging_objects")
    if not isinstance(staging, list):
        raise ValueError("staging_objects must be a list")
    stranded, accounted, seen_keys = [], [], set()
    for entry in staging:
        if not isinstance(entry, dict):
            raise ValueError(f"staging object must be an object: {entry!r}")
        key = entry.get("key")
        if not isinstance(key, str) or not key.strip():
            raise ValueError(f"staging object has no key: {entry!r}")
        if key in seen_keys:
            raise ValueError(f"staging objects name key {key!r} twice")
        seen_keys.add(key)
        digest = entry.get("sha256")
        if digest is not None and (
            not isinstance(digest, str) or not SHA256.fullmatch(digest)
        ):
            raise ValueError(f"staging object {key!r} has a malformed sha256")
        # No hash means unproven: stranded, never accounted.
        if digest is not None and digest in known:
            accounted.append(key)
        else:
            stranded.append(key)

    uploads = payload.get("incomplete_uploads")
    if not isinstance(uploads, list):
        raise ValueError("incomplete_uploads must be a list")
    abort, seen_uploads = [], set()
    for entry in uploads:
        if not isinstance(entry, dict):
            raise ValueError(f"incomplete upload must be an object: {entry!r}")
        key, upload_id = entry.get("key"), entry.get("upload_id")
        if not isinstance(key, str) or not key.strip():
            raise ValueError(f"incomplete upload has no key: {entry!r}")
        if not isinstance(upload_id, str) or not upload_id.strip():
            raise ValueError(f"incomplete upload {key!r} has no upload_id")
        if upload_id in seen_uploads:
            raise ValueError(f"incomplete uploads name id {upload_id!r} twice")
        seen_uploads.add(upload_id)
        initiated = _timestamp(
            entry.get("initiated_at"), f"initiated_at for {key!r}"
        )
        if initiated > now:
            # An upload initiated in the future means the listing and
            # the clock disagree; age arithmetic on it is meaningless
            # and must not read as "young, leave alone" forever.
            raise ValueError(
                f"incomplete upload {key!r} initiated_at is in the future"
            )
        if initiated <= cutoff:
            abort.append({"key": key, "upload_id": upload_id})

    return {
        "abort_uploads": abort,
        "stranded_objects": stranded,
        "accounted_objects": accounted,
    }


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("listing", help="JSON staging listing (see module doc)")
    parser.add_argument("--grace-hours", type=float, default=DEFAULT_GRACE_HOURS)
    args = parser.parse_args(argv)
    with open(args.listing, encoding="utf-8") as handle:
        payload = json.load(handle)
    plan = reconcile(payload, grace_hours=args.grace_hours)
    print(json.dumps(plan, indent=2))
    return 1 if plan["abort_uploads"] or plan["stranded_objects"] else 0


if __name__ == "__main__":
    sys.exit(main())
