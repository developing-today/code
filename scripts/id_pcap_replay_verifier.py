#!/usr/bin/env python3
"""ID-PCAP-v1 phase-capture / offline replay verifier core (#21453).

Bounded slice: the decision rules a capture writer and an offline
replay verifier must enforce, independent of the graph/archive
encoding. Commitments are BLAKE3 digests (32 bytes, lowercase hex);
receipts chain by previous-phase receipt id; credentials are stripped
before capture, never captured-and-redacted; replay is zero-network
and deterministic.
"""
from __future__ import annotations

import re
from dataclasses import dataclass, field

_DIGEST = re.compile(r"^[0-9a-f]{64}$")
_CREDENTIAL_KEYS = {"token", "secret", "password", "authorization",
                    "api_key", "private_key", "cookie", "session"}


def _is_digest(value: object) -> bool:
    return isinstance(value, str) and bool(_DIGEST.match(value))


@dataclass(frozen=True)
class PhaseCapture:
    phase_id: str
    input_commitment: str
    dep_commitment: str
    output_commitment: str
    prev_receipt_cid: str | None
    fields: tuple[tuple[str, str], ...] = ()


@dataclass(frozen=True)
class Receipt:
    phase_id: str
    role: str  # "gatherer_witness" | "compute_verifier"
    signer: str
    receipt_cid: str


def validate_capture(capture: PhaseCapture,
                     expected_prev_cid: str | None) -> list[str]:
    findings: list[str] = []
    for name in ("input_commitment", "dep_commitment", "output_commitment"):
        if not _is_digest(getattr(capture, name)):
            findings.append(f"{name} is not a BLAKE3 digest")
    if capture.prev_receipt_cid != expected_prev_cid:
        findings.append("prev_phase_receipt_cid does not chain to the "
                        "previous phase receipt")
    for key, _ in capture.fields:
        if key.lower() in _CREDENTIAL_KEYS:
            findings.append(f"credential field {key!r} present in capture; "
                            "strip before capture, never redact after")
    return findings


def validate_receipts(phase_id: str, receipts: list[Receipt]) -> list[str]:
    findings: list[str] = []
    roles = {}
    for receipt in receipts:
        if receipt.phase_id != phase_id:
            findings.append("receipt names a different phase")
        if receipt.role in roles:
            findings.append(f"duplicate {receipt.role} receipt")
        roles[receipt.role] = receipt
    witness = roles.get("gatherer_witness")
    verifier = roles.get("compute_verifier")
    if witness is None:
        findings.append("missing Gatherer Witness receipt")
    if verifier is None:
        findings.append("missing Compute Verifier receipt")
    if witness and verifier and witness.signer == verifier.signer:
        findings.append("witness and verifier must be distinct signers")
    return findings


@dataclass(frozen=True)
class ReplayScope:
    phases: frozenset[str]
    network_allowed: bool = False


def verify_replay(capture: PhaseCapture, scope: ReplayScope,
                  recomputed_output: str,
                  network_attempts: int) -> list[str]:
    findings: list[str] = []
    if capture.phase_id not in scope.phases:
        findings.append("phase outside the scoped-replayable encryption scope")
    if scope.network_allowed or network_attempts:
        findings.append("offline replay must make zero network attempts")
    if not _is_digest(recomputed_output):
        findings.append("recomputed output is not a BLAKE3 digest")
    elif recomputed_output != capture.output_commitment:
        findings.append("replay output commitment does not match capture")
    return findings


def self_check() -> None:
    digest = "a" * 64
    capture = PhaseCapture("p1", digest, digest, digest, None)
    assert validate_capture(capture, None) == []
    assert validate_capture(capture, "cid-prev")
    receipts = [Receipt("p1", "gatherer_witness", "g", "c1"),
                Receipt("p1", "compute_verifier", "v", "c2")]
    assert validate_receipts("p1", receipts) == []
    assert verify_replay(capture, ReplayScope(frozenset({"p1"})), digest, 0) == []


if __name__ == "__main__":
    self_check()
    print("id_pcap_replay_verifier self-check ok")
