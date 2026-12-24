#!/usr/bin/env python3
"""Provenance revocation/expiry guard for installed Roc modules (#26108).

Recording compiler version+digest per module (earlier slices) is only
useful if a receipt can go bad: a revoked compiler digest, an expired
or future-dated receipt, an unpinned version string, or a digest that
no longer matches the expected compiler must be named, never silently
trusted. Pure stdlib; caller supplies receipts and the revocation set.
Days are integer epoch-days supplied by the caller (no wall clock).
"""

from __future__ import annotations

import re

_PINNED = re.compile(r"^\d+\.\d+(\.\d+)?([-.+][0-9A-Za-z.-]+)?$")
_HEX64 = re.compile(r"^[0-9a-f]{64}$")


def _norm_digest(value):
    if not isinstance(value, str):
        return ""
    v = value.strip().lower()
    return v[7:] if v.startswith("sha256:") else v


def check_receipts(receipts, revoked_digests, now_day, max_age_days=90):
    """receipts: [{module, compiler_version, compiler_digest,
    recorded_day, expected_digest?}]. Returns sorted findings."""
    findings = []
    revoked = {_norm_digest(d) for d in revoked_digests}
    seen = set()
    for row in receipts:
        module = row.get("module") or "<unnamed>"
        if module in seen:
            findings.append(f"duplicate-module:{module}")
        seen.add(module)
        version = row.get("compiler_version")
        if not version:
            findings.append(f"missing-version:{module}")
        elif not _PINNED.match(str(version)):
            findings.append(f"unpinned-version:{module}:{version}")
        digest = _norm_digest(row.get("compiler_digest"))
        if not digest:
            findings.append(f"missing-digest:{module}")
        elif not _HEX64.match(digest):
            findings.append(f"malformed-digest:{module}")
        else:
            if digest in revoked:
                findings.append(f"revoked-compiler:{module}")
            expected = _norm_digest(row.get("expected_digest"))
            if expected and expected != digest:
                findings.append(f"digest-mismatch:{module}")
        recorded = row.get("recorded_day")
        if not isinstance(recorded, int):
            findings.append(f"missing-recorded-day:{module}")
        elif recorded > now_day:
            findings.append(f"future-receipt:{module}")
        elif now_day - recorded > max_age_days:
            findings.append(f"expired-receipt:{module}:{now_day - recorded}d")
    return sorted(findings)


def _self_check():
    good = [
        {
            "module": "cards",
            "compiler_version": "0.0.1",
            "compiler_digest": "a" * 64,
            "recorded_day": 100,
        }
    ]
    assert check_receipts(good, [], 110) == []
    bad = [dict(good[0], compiler_version="latest")]
    assert "unpinned-version:cards:latest" in check_receipts(bad, [], 110)
    assert "revoked-compiler:cards" in check_receipts(good, ["a" * 64], 110)
    assert "expired-receipt:cards:200d" in check_receipts(good, [], 300)
    print("roc_provenance_revocation_guard self-check ok")


if __name__ == "__main__":
    _self_check()
