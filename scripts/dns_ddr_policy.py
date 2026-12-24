#!/usr/bin/env python3
"""Encrypted DNS stub resolver DDR security policy (#26944, RFC 9462).

Discovery of Designated Resolvers: a stub queries ``_dns.resolver.arpa``
SVCB records to learn an encrypted-DNS upgrade for its unencrypted
resolver.  The security-critical distinction is *verified* discovery
(the designated resolver is authenticated, e.g. DNSSEC-validated answer
or a certificate valid for the resolver name) versus *opportunistic*
discovery, which is only safe when the designated resolver is the same
operator as the unencrypted one -- operationalised by RFC 9462 as the
designated resolver's address matching the unencrypted resolver's.
Upgrading to an unrelated, unauthenticated designated resolver hands
all queries to whoever answered the SVCB query.

evaluate() classifies one SVCB record and returns upgrade/stay/reject.
"""
from __future__ import annotations

import ipaddress
import json
import sys

ENCRYPTED_ALPN = {"dot": "DoT", "doq": "DoQ", "h2": "DoH", "h3": "DoH"}
MAX_TTL = 86400


def _is_ip(value: str) -> bool:
    try:
        ipaddress.ip_address(value)
        return True
    except ValueError:
        return False


def evaluate(record: dict, *, unencrypted_resolver_ip: str,
             dnssec_validated: bool = False,
             cert_valid_for_resolver: bool = False) -> dict:
    """record keys: priority, target, alpn (list), port, dohpath,
    addresses (list of IPs for target), ttl."""
    reasons: list[str] = []
    priority = record.get("priority")
    target = str(record.get("target") or "")
    alpn = [str(a).lower() for a in record.get("alpn") or []]
    addresses = [str(a) for a in record.get("addresses") or []]

    if priority == 0:
        # AliasMode: follow the alias, never upgrade directly from it.
        if not target or target == ".":
            return {"decision": "reject",
                    "reasons": ["AliasMode SVCB without a target name"]}
        return {"decision": "stay",
                "reasons": [f"AliasMode record: re-query {target}"]}
    if not isinstance(priority, int) or priority < 0:
        reasons.append("missing/invalid SVCB priority")
    if not target or target == ".":
        reasons.append("ServiceMode record without a target name")
    elif _is_ip(target):
        reasons.append("SVCB target must be a name, not an IP literal "
                       "(certificate validation needs a name)")
    encrypted = [a for a in alpn if a in ENCRYPTED_ALPN]
    if not encrypted:
        reasons.append(f"no encrypted-DNS ALPN in {alpn or '[]'}")
    if any(a in ("h2", "h3") for a in encrypted):
        dohpath = record.get("dohpath") or ""
        if "{?dns}" not in dohpath:
            reasons.append("DoH record without a dohpath {?dns} template")
    ttl = record.get("ttl")
    if ttl is not None and not (0 < ttl <= MAX_TTL):
        reasons.append(f"implausible SVCB TTL {ttl}")
    if reasons:
        return {"decision": "reject", "reasons": reasons}

    verified = dnssec_validated or cert_valid_for_resolver
    same_operator = unencrypted_resolver_ip in addresses
    if verified:
        return {"decision": "upgrade", "mode": "verified",
                "transports": [ENCRYPTED_ALPN[a] for a in encrypted],
                "reasons": ["designated resolver authenticated"]}
    if same_operator:
        return {"decision": "upgrade", "mode": "opportunistic",
                "transports": [ENCRYPTED_ALPN[a] for a in encrypted],
                "reasons": ["designated resolver address matches the "
                            "unencrypted resolver (same operator)"]}
    return {"decision": "reject",
            "reasons": ["unauthenticated designated resolver at a "
                        "different address than the unencrypted resolver: "
                        "upgrading would hand queries to an unverified "
                        "operator"]}


def main(argv: list[str]) -> int:
    record = json.loads(argv[1]) if len(argv) > 1 else {
        "priority": 1, "target": "dns.example.net", "alpn": ["dot"],
        "port": 853, "addresses": ["192.0.2.53"], "ttl": 3600,
    }
    result = evaluate(record, unencrypted_resolver_ip="192.0.2.53")
    print(json.dumps(result, indent=2))
    return 0 if result["decision"] == "upgrade" else 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
