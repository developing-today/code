#!/usr/bin/env python3
"""RFC 9540 OHTTP discovery and key-consistency checklist (#26926).

Dynamic OHTTP discovery via SVCB/HTTPS records (``ohttp`` key,
``dohpath`` for Oblivious DoH) is only safe when the discovered
key configuration is consistent across channels, relay redirects
on ``/.well-known/ohttp-gateway`` are cached with a bounded TTL,
and key fetches (``application/ohttp-keys``) cannot be used to
target or fingerprint individual clients. This module validates
one client discovery profile and returns stable finding codes;
empty means dynamic discovery may be enabled.
"""

from __future__ import annotations

MAX_REDIRECT_CACHE_SECONDS = 24 * 3600


def validate_ohttp_discovery(record):
    """Return finding codes for one OHTTP discovery profile.

    Expected keys: discovery (str: "svcb"/"static"), ohttp_svcparam
    (bool), dohpath (str|None), gateway_well_known (bool),
    redirect_cache_seconds (int|None), key_fingerprint_dns (str),
    key_fingerprint_https (str), key_fetch_partitioned (bool),
    key_fetch_sends_credentials (bool), relay_and_target_same_origin
    (bool), key_rotation_overlap (bool).
    """
    findings = []
    if record.get("discovery") == "static":
        return []  # checklist governs dynamic discovery only
    if record.get("discovery") != "svcb":
        findings.append("unknown-discovery-mode")
    if not record.get("ohttp_svcparam"):
        findings.append("missing-ohttp-svcparam")
    dohpath = record.get("dohpath")
    if dohpath is not None:
        if "{?dns}" not in dohpath:
            findings.append("dohpath-missing-dns-template")
        if not dohpath.startswith("/"):
            findings.append("dohpath-not-absolute-path")
    if not record.get("gateway_well_known"):
        findings.append("missing-well-known-ohttp-gateway")
    ttl = record.get("redirect_cache_seconds")
    if ttl is None:
        findings.append("redirect-cache-ttl-unbounded")
    elif ttl <= 0:
        findings.append("redirect-cache-ttl-nonpositive")
    elif ttl > MAX_REDIRECT_CACHE_SECONDS:
        findings.append("redirect-cache-ttl-too-long")
    dns_fp = record.get("key_fingerprint_dns")
    https_fp = record.get("key_fingerprint_https")
    if not dns_fp or not https_fp:
        findings.append("key-fingerprint-missing-channel")
    elif dns_fp != https_fp:
        # A key that differs between DNS discovery and the HTTPS
        # fetch is exactly the substitution dynamic discovery
        # must not silently accept.
        findings.append("key-fingerprint-mismatch")
    if not record.get("key_fetch_partitioned"):
        findings.append("key-fetch-not-partitioned")
    if record.get("key_fetch_sends_credentials"):
        findings.append("key-fetch-sends-credentials")
    if record.get("relay_and_target_same_origin"):
        findings.append("relay-target-same-origin")
    if not record.get("key_rotation_overlap"):
        findings.append("no-key-rotation-overlap")
    return sorted(findings)


def discovery_may_be_enabled(record):
    return validate_ohttp_discovery(record) == []


def _good():
    return {
        "discovery": "svcb",
        "ohttp_svcparam": True,
        "dohpath": "/dns-query{?dns}",
        "gateway_well_known": True,
        "redirect_cache_seconds": 3600,
        "key_fingerprint_dns": "sha256:abc",
        "key_fingerprint_https": "sha256:abc",
        "key_fetch_partitioned": True,
        "key_fetch_sends_credentials": False,
        "relay_and_target_same_origin": False,
        "key_rotation_overlap": True,
    }


def _self_check():
    assert validate_ohttp_discovery(_good()) == []
    bad = dict(
        _good(), key_fingerprint_https="sha256:xyz", key_fetch_sends_credentials=True
    )
    codes = validate_ohttp_discovery(bad)
    assert "key-fingerprint-mismatch" in codes
    assert "key-fetch-sends-credentials" in codes
    print("ohttp_discovery_checklist self-check ok")


if __name__ == "__main__":
    _self_check()
