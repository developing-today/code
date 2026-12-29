#!/usr/bin/env python3
"""Diagnostic envelope field-allowlist policy (#22119, IDEA-0067).

Diagnostic exports record only operation category, capability class,
app version, outcome, evidence source and a coarse time interval.
Resource names, payloads, bearer tokens and anything not on the
allowlist never enter general telemetry. Pure policy core:

- `build_envelope` accepts a raw record and emits only allowlisted
  fields, each validated against a closed vocabulary / shape;
  unknown fields are dropped and *named* in `dropped` so callers
  can see what was withheld (never their values).
- Values that look like secrets (long token-like strings) in an
  allowlisted field refuse the envelope rather than being redacted
  silently.
- Timestamps are bucketed to the hour; exact instants never export.
- Aggregation counts by (category, outcome) only, with small-cell
  suppression below a floor so rare events cannot single out a user.
Host wiring (export transport, consent) remains on #22119.
"""

import re
import sys

ALLOWLIST = (
    "operation_category",
    "capability_class",
    "app_version",
    "outcome",
    "evidence_source",
)
CATEGORIES = frozenset(
    {"sync", "share", "auth", "storage", "render", "network", "update", "other"}
)
OUTCOMES = frozenset({"ok", "refused", "error", "timeout", "cancelled"})
SOURCES = frozenset({"local", "peer", "server", "self-test"})
_VERSION = re.compile(r"^\d+\.\d+\.\d+$")
_TOKENLIKE = re.compile(r"^[A-Za-z0-9_\-]{24,}$")
SMALL_CELL_FLOOR = 5


def bucket_time(epoch_seconds):
    if not isinstance(epoch_seconds, (int, float)) or epoch_seconds < 0:
        raise ValueError("timestamp must be non-negative epoch seconds")
    return int(epoch_seconds // 3600) * 3600


def build_envelope(record):
    if not isinstance(record, dict):
        raise ValueError("record must be a dict")
    dropped = sorted(k for k in record if k not in ALLOWLIST and k != "timestamp")
    env = {}
    for field in ALLOWLIST:
        if field not in record:
            raise ValueError("missing allowlisted field %r" % field)
        value = record[field]
        if not isinstance(value, str) or not value:
            raise ValueError("field %r must be a non-empty string" % field)
        if _TOKENLIKE.match(value):
            raise ValueError("field %r looks like a secret token" % field)
        env[field] = value
    if env["operation_category"] not in CATEGORIES:
        raise ValueError("unknown operation_category")
    if env["outcome"] not in OUTCOMES:
        raise ValueError("unknown outcome")
    if env["evidence_source"] not in SOURCES:
        raise ValueError("unknown evidence_source")
    if not _VERSION.match(env["app_version"]):
        raise ValueError("app_version must be x.y.z")
    if "timestamp" in record:
        env["time_bucket"] = bucket_time(record["timestamp"])
    return env, dropped


def aggregate(envelopes, floor=SMALL_CELL_FLOOR):
    counts = {}
    for env in envelopes:
        key = (env["operation_category"], env["outcome"])
        counts[key] = counts.get(key, 0) + 1
    return {k: v for k, v in sorted(counts.items()) if v >= floor}


def self_check():
    rec = {
        "operation_category": "sync",
        "capability_class": "store",
        "app_version": "1.2.3",
        "outcome": "ok",
        "evidence_source": "local",
        "timestamp": 3600 + 59,
        "resource_name": "secret-doc",
        "payload": "...",
    }
    env, dropped = build_envelope(rec)
    assert env["time_bucket"] == 3600
    assert dropped == ["payload", "resource_name"]
    assert "secret-doc" not in repr(env)
    print("diagnostic_envelope self-check ok")


if __name__ == "__main__":
    self_check()
    sys.exit(0)
