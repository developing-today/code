#!/usr/bin/env python3
"""Commitment binding guard for hidden-information helpers (#26103).

Per-viewer redaction and reveal windows were pinned by earlier
lanes; this core judges the commitments themselves: a commitment
must be a well-formed digest under a strong algorithm, one
commitment must not bind two players, a nonce must never be reused
across openings, nothing may be revealed before the reveal phase,
and a sha256 opening must actually hash to the commitment it claims
to open. Pure stdlib; records are dicts with player/commitment and
optional algorithm/value/nonce/revealed fields.
"""

from __future__ import annotations
import hashlib
import re

_WEAK = {"md5", "sha1"}
_HEX = re.compile(r"^[0-9a-fA-F]+$")


def check_commitments(records, phase="commit"):
    findings = []
    by_commitment = {}
    by_nonce = {}
    for rec in records:
        player = rec.get("player")
        commitment = rec.get("commitment")
        algorithm = (rec.get("algorithm") or "sha256").lower()
        if not player:
            findings.append("missing-player")
            continue
        if algorithm in _WEAK:
            findings.append(f"weak-digest:{player}:{algorithm}")
        if (
            not commitment
            or not _HEX.match(str(commitment))
            or len(str(commitment)) < 32
        ):
            findings.append(f"malformed-commitment:{player}")
            continue
        key = str(commitment).lower()
        if key in by_commitment and by_commitment[key] != player:
            findings.append(f"commitment-shared:{by_commitment[key]}:{player}")
        by_commitment.setdefault(key, player)
        nonce = rec.get("nonce")
        if nonce is not None:
            if nonce in by_nonce and by_nonce[nonce] != player:
                findings.append(f"nonce-reuse:{by_nonce[nonce]}:{player}")
            by_nonce.setdefault(nonce, player)
        if rec.get("revealed") and phase != "reveal":
            findings.append(f"early-reveal:{player}:phase-{phase}")
        value = rec.get("value")
        if value is not None and nonce is not None and algorithm == "sha256":
            digest = hashlib.sha256(f"{value}:{nonce}".encode()).hexdigest()
            if digest != key:
                findings.append(f"opening-mismatch:{player}")
    return sorted(set(findings))


def _self_check():
    import hashlib as h

    c = h.sha256(b"rock:n1").hexdigest()
    ok = [
        {
            "player": "p1",
            "commitment": c,
            "value": "rock",
            "nonce": "n1",
            "revealed": True,
        }
    ]
    assert check_commitments(ok, phase="reveal") == []
    assert "early-reveal:p1:phase-commit" in check_commitments(ok)
    print("hidden_commitment_binding_guard self-check ok")


if __name__ == "__main__":
    _self_check()
