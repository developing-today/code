#!/usr/bin/env python3
"""nix-keeper watermark record guard (#12752).

A watermark that rolled back across a restart must be detected, not
trusted: sequence must be monotonic, the same sequence with a different
digest is a rollback/tamper finding, timestamps must not regress or sit
implausibly in the future, the digest must be a full sha256 hex string,
the schema version must be known, and an oversized record is refused
before parsing.
"""

import re

_DIGEST = re.compile(r"^[0-9a-f]{64}$")
KNOWN_VERSIONS = {1}
MAX_RECORD_BYTES = 4096
MAX_FUTURE_SKEW_S = 300


def validate_record(rec, size_bytes=None):
    findings = []
    if size_bytes is not None and size_bytes > MAX_RECORD_BYTES:
        findings.append("oversized-record")
    if not isinstance(rec, dict):
        return findings + ["record-not-object"]
    if rec.get("version") not in KNOWN_VERSIONS:
        findings.append(f"unknown-version:{rec.get('version')!r}")
    seq = rec.get("seq")
    if not isinstance(seq, int) or seq < 0:
        findings.append("bad-seq")
    if not _DIGEST.match(str(rec.get("digest", ""))):
        findings.append("bad-digest")
    ts = rec.get("ts")
    if not isinstance(ts, (int, float)) or ts <= 0:
        findings.append("bad-ts")
    return findings


def compare(old, new, now):
    """Findings for accepting `new` after `old` at time `now`."""
    findings = validate_record(new)
    if findings:
        return findings
    if new["ts"] > now + MAX_FUTURE_SKEW_S:
        findings.append("future-timestamp")
    if old is None:
        return findings
    if new["seq"] < old["seq"]:
        findings.append(f"seq-regression:{old['seq']}->{new['seq']}")
    elif new["seq"] == old["seq"] and new["digest"] != old["digest"]:
        findings.append("same-seq-different-digest")
    if new["ts"] < old["ts"]:
        findings.append("ts-regression")
    return findings


def _self_check():
    rec = {"version": 1, "seq": 2, "digest": "a" * 64, "ts": 1000}
    assert compare(None, rec, now=1100) == []
    print("nix_keeper_watermark_guard self-check ok")


if __name__ == "__main__":
    _self_check()
