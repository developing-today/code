#!/usr/bin/env python3
"""QUIC applicability, TCP fallback and 0-RTT replay guardrails (#26935).

QUIC is not a drop-in TCP replacement: UDP may be blocked or
throttled on the path, so a working TCP fallback must exist and be
exercised; and 0-RTT early data is replayable by construction, so
it may only carry idempotent requests behind replay protection
(single-use tickets / server-side replay cache) with a bounded
early-data size. This module audits one endpoint/client profile
and returns stable finding codes; empty means the profile holds.
"""
from __future__ import annotations

MAX_EARLY_DATA_BYTES = 16 * 1024
IDEMPOTENT_METHODS = {"GET", "HEAD", "OPTIONS", "PUT", "DELETE"}


def audit_quic_profile(record):
    """Return finding codes for one QUIC deployment profile.

    Expected keys: quic_enabled, udp_path_verified (bool|None),
    tcp_fallback (bool), tcp_fallback_tested (bool),
    zero_rtt_enabled (bool), early_data_methods (list[str]),
    replay_protection (str|None: "single-use-ticket" /
    "replay-cache"), max_early_data_bytes (int|None),
    version_negotiation (bool), connection_migration (bool),
    migration_privacy_reviewed (bool).
    """
    findings = []
    if not record.get("quic_enabled"):
        return ["quic-not-enabled"]
    if record.get("udp_path_verified") is None:
        findings.append("udp-path-unverified")
    if not record.get("tcp_fallback"):
        # UDP-blocked networks are common; without TCP fallback
        # QUIC-only endpoints are unreachable there.
        findings.append("no-tcp-fallback")
    elif not record.get("tcp_fallback_tested"):
        findings.append("tcp-fallback-untested")
    if record.get("udp_path_verified") is False \
            and not record.get("tcp_fallback"):
        findings.append("udp-blocked-and-no-fallback")
    if not record.get("version_negotiation"):
        findings.append("version-negotiation-disabled")
    if record.get("zero_rtt_enabled"):
        methods = record.get("early_data_methods") or []
        if not methods:
            findings.append("early-data-methods-undeclared")
        for method in methods:
            if method.upper() not in IDEMPOTENT_METHODS:
                findings.append(
                    f"non-idempotent-early-data:{method.upper()}")
        if record.get("replay_protection") not in (
                "single-use-ticket", "replay-cache"):
            findings.append("zero-rtt-without-replay-protection")
        cap = record.get("max_early_data_bytes")
        if cap is None:
            findings.append("early-data-unbounded")
        elif cap <= 0:
            findings.append("early-data-cap-nonpositive")
        elif cap > MAX_EARLY_DATA_BYTES:
            findings.append("early-data-cap-too-large")
    if record.get("connection_migration") \
            and not record.get("migration_privacy_reviewed"):
        # Migration exposes linkability across networks; enabling
        # it needs an explicit privacy review, not a default.
        findings.append("migration-without-privacy-review")
    return sorted(findings)


def profile_is_sound(record):
    return audit_quic_profile(record) == []


def _good():
    return {
        "quic_enabled": True, "udp_path_verified": True,
        "tcp_fallback": True, "tcp_fallback_tested": True,
        "zero_rtt_enabled": True, "early_data_methods": ["GET"],
        "replay_protection": "single-use-ticket",
        "max_early_data_bytes": 8192,
        "version_negotiation": True,
        "connection_migration": False,
        "migration_privacy_reviewed": False,
    }


def _self_check():
    assert audit_quic_profile(_good()) == []
    bad = dict(_good(), tcp_fallback=False,
               early_data_methods=["POST"], replay_protection=None)
    codes = audit_quic_profile(bad)
    assert "no-tcp-fallback" in codes
    assert "non-idempotent-early-data:POST" in codes
    assert "zero-rtt-without-replay-protection" in codes
    print("quic_applicability_guard self-check ok")


if __name__ == "__main__":
    _self_check()
