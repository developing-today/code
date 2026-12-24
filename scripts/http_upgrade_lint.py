#!/usr/bin/env python3
"""HTTP Upgrade pairing / gateway forwarding lint (#25644).

RFC 9110 section 7.8: a 101 (Switching Protocols) response and a 426
(Upgrade Required) response carry an Upgrade header field listing the
protocols, and Upgrade is only meaningful paired with
"Connection: Upgrade" (it is a connection-specific field).  Upgrade
and Connection are hop-by-hop: an HTTP/2 or HTTP/3 hop must never
receive them raw -- protocol switching there is Extended CONNECT
(RFC 8441 / RFC 9220), not an Upgrade header.
"""

from __future__ import annotations

H2_H3 = {"http/2", "h2", "http/3", "h3"}
HOP_BY_HOP = {
    "connection",
    "upgrade",
    "keep-alive",
    "proxy-connection",
    "te",
    "trailer",
    "transfer-encoding",
}


def _norm(headers: dict) -> dict:
    return {str(k).lower(): str(v) for k, v in headers.items()}


def _tokens(value: str) -> list[str]:
    return [t.strip().lower() for t in value.split(",") if t.strip()]


def audit_response(status: int, headers: dict) -> list[str]:
    """Findings for one HTTP/1.1 response's Upgrade usage."""
    h = _norm(headers)
    findings = []
    upgrade = h.get("upgrade")
    conn_tokens = _tokens(h.get("connection", ""))
    if status == 101:
        if not upgrade:
            findings.append(
                "101 Switching Protocols without an "
                "Upgrade header naming the new protocol"
            )
        if "upgrade" not in conn_tokens:
            findings.append("101 response must pair Upgrade with 'Connection: Upgrade'")
    if status == 426 and not upgrade:
        findings.append(
            "426 Upgrade Required without an Upgrade "
            "header listing acceptable protocols"
        )
    if upgrade and status != 101 and "upgrade" not in conn_tokens:
        findings.append(
            f"Upgrade header on a {status} response without "
            "'Connection: Upgrade' pairing"
        )
    if (
        upgrade
        and any("/" not in p and p.lower() == "h2c" for p in _tokens(upgrade))
        and status == 101
    ):
        findings.append(
            "101 upgrade to h2c is obsolete (RFC 9113 "
            "deprecates h2c upgrade); use prior knowledge"
        )
    return findings


def audit_hop(
    to_protocol: str, headers: dict, extended_connect: bool = False
) -> list[str]:
    """Findings for headers a gateway is about to send on the next hop.
    Raw hop-by-hop fields must be stripped before an h2/h3 hop; a
    protocol switch there needs Extended CONNECT translation."""
    if to_protocol.lower() not in H2_H3:
        return []
    h = _norm(headers)
    findings = []
    leaked = sorted(HOP_BY_HOP & set(h))
    for name in leaked:
        findings.append(
            f"hop-by-hop header {name!r} forwarded raw onto "
            f"{to_protocol}; strip it at the gateway"
        )
    if "upgrade" in h and not extended_connect:
        findings.append(
            "Upgrade forwarded to an HTTP/2/3 hop without Extended CONNECT translation"
        )
    return findings


def _self_check() -> None:
    good = {"Upgrade": "websocket", "Connection": "Upgrade"}
    assert audit_response(101, good) == []
    assert audit_response(101, {"Upgrade": "websocket"})
    assert audit_response(426, {})
    assert audit_response(200, {"Upgrade": "websocket"})
    assert audit_hop("http/2", good)
    assert audit_hop("http/1.1", good) == []
    assert audit_hop("h3", {":protocol": "websocket"}, extended_connect=True) == []
    print("http_upgrade_lint self-check ok")


if __name__ == "__main__":
    _self_check()
