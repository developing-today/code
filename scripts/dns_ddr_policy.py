#!/usr/bin/env python3
"""Encrypted DNS stub-resolver DDR policy (RFC 9462).

Issue #26944: disposition for Discovery of Designated Resolvers.
Policy: adopt DDR in *verified* mode only -- opportunistic upgrade is
allowed solely when the designated resolver's address hints include the
unencrypted resolver's own address (same-operator evidence); otherwise
the designated name must be validated (ADN) before use. Strict mode
refuses cleartext fallback when DDR yields no usable designated
resolver.
"""

from __future__ import annotations

ENCRYPTED_ALPNS = {"h2", "h3", "dot"}  # DoH, DoH3, DoT
DDR_QUERY_NAME = "_dns.resolver.arpa"


def evaluate_ddr(
    unencrypted_ip: str, svc_records: list[dict], mode: str = "verified"
) -> dict:
    """Decide whether to upgrade to a designated encrypted resolver.

    svc_records: SVCB records from _dns.resolver.arpa, each
    {"priority": int, "target": str, "alpn": [str],
     "ipv4hint": [str], "ipv6hint": [str], "adn_validated": bool}.
    """
    if mode not in ("opportunistic", "verified", "strict"):
        return {"decision": "reject", "reasons": [f"unknown mode {mode!r}"]}

    usable = []
    reasons: list[str] = []
    for rec in svc_records:
        target = (rec.get("target") or "").rstrip(".")
        if rec.get("priority", 0) == 0:
            reasons.append(f"{target}: AliasMode record, follow alias first")
            continue
        if target in ("resolver.arpa", ""):
            reasons.append("designated target loops to resolver.arpa")
            continue
        alpns = set(rec.get("alpn") or [])
        if not alpns & ENCRYPTED_ALPNS:
            reasons.append(f"{target}: no encrypted-DNS ALPN {sorted(alpns)}")
            continue
        hints = list(rec.get("ipv4hint") or []) + list(rec.get("ipv6hint") or [])
        same_operator = unencrypted_ip in hints
        if mode == "opportunistic" and not same_operator:
            reasons.append(f"{target}: hints do not include {unencrypted_ip}")
            continue
        if mode in ("verified", "strict") and not (
            same_operator or rec.get("adn_validated")
        ):
            reasons.append(f"{target}: neither same-operator hints nor ADN validation")
            continue
        usable.append(
            {
                "target": target,
                "alpn": sorted(alpns & ENCRYPTED_ALPNS),
                "same_operator": same_operator,
            }
        )

    if usable:
        return {"decision": "upgrade", "designated": usable, "reasons": reasons}
    if mode == "strict":
        return {
            "decision": "reject",
            "reasons": reasons
            + [
                "strict mode: no usable designated resolver, cleartext fallback refused"
            ],
        }
    return {"decision": "stay_cleartext", "reasons": reasons}


if __name__ == "__main__":
    demo = evaluate_ddr(
        "192.0.2.53",
        [
            {
                "priority": 1,
                "target": "dns.example.net",
                "alpn": ["h2"],
                "ipv4hint": ["192.0.2.53"],
                "adn_validated": False,
            }
        ],
    )
    print("dns_ddr_policy:", demo["decision"])
