#!/usr/bin/env python3
"""Reverse-proxy Upgrade/Connection forwarding checks (#25875).

Protocol switching differs by HTTP version:

- HTTP/1.1 WebSocket proxying needs ``proxy_http_version 1.1`` plus
  hop-by-hop forwarding of ``Upgrade`` and ``Connection: Upgrade``;
  without both, the handshake silently degrades to a plain request.
- HTTP/2+ has no hop-by-hop headers: connection-specific fields are
  forbidden, and WebSocket runs over Extended CONNECT (RFC 8441 /
  RFC 9220) negotiated via ALPN.  Forwarding ``Upgrade``/``Connection``
  there is a protocol error, not a feature.
- A ``426 Upgrade Required`` response must name the required protocol
  in an ``Upgrade`` header (RFC 9110 section 15.5.22); on HTTP/1.1 it
  also carries the ``Connection: Upgrade`` token.

A route is a dict: name, upstream_http_version ("1.1"/"2"/"3"),
websocket (bool), proxy_http_version, forward_headers (list),
extended_connect (bool), alpn (list), and optionally
upgrade_required: {"status": 426, "headers": {...}}.
"""

from __future__ import annotations

import json
import sys

HOP_BY_HOP = {"upgrade", "connection", "keep-alive", "proxy-connection",
              "te", "trailer", "transfer-encoding"}


def _headers(route: dict) -> set[str]:
    return {h.strip().lower() for h in route.get("forward_headers", [])}


def _connection_tokens(headers: dict) -> set[str]:
    for name, value in headers.items():
        if name.lower() == "connection":
            return {t.strip().lower() for t in str(value).split(",")}
    return set()


def validate_route(route: dict) -> list[str]:
    """Return findings for one proxy route; empty means sound."""
    findings: list[str] = []
    version = str(route.get("upstream_http_version", "1.1"))
    forwarded = _headers(route)
    websocket = bool(route.get("websocket"))

    if version == "1.1":
        if websocket:
            if str(route.get("proxy_http_version", "")) != "1.1":
                findings.append(
                    "websocket over HTTP/1.1 requires "
                    "proxy_http_version 1.1")
            for header in ("upgrade", "connection"):
                if header not in forwarded:
                    findings.append(
                        f"websocket over HTTP/1.1 must forward "
                        f"the {header} header")
        elif "upgrade" in forwarded and "connection" not in forwarded:
            findings.append(
                "forwarding Upgrade without Connection breaks the "
                "hop-by-hop token contract")
    elif version in ("2", "3"):
        leaked = forwarded & HOP_BY_HOP
        if leaked:
            findings.append(
                "HTTP/2+ forbids connection-specific headers; "
                f"do not forward: {', '.join(sorted(leaked))}")
        if websocket:
            if not route.get("extended_connect"):
                findings.append(
                    "websocket over HTTP/2+ requires Extended CONNECT")
            expected_alpn = "h2" if version == "2" else "h3"
            alpn = route.get("alpn") or []
            if alpn and expected_alpn not in alpn:
                findings.append(
                    f"ALPN must offer {expected_alpn} for "
                    f"HTTP/{version} websocket routes")
    else:
        findings.append(f"unknown upstream_http_version {version!r}")

    response = route.get("upgrade_required")
    if response is not None:
        if response.get("status") != 426:
            findings.append("upgrade_required response must be 426")
        headers = response.get("headers", {})
        upgrade = next(
            (v for k, v in headers.items() if k.lower() == "upgrade"),
            None)
        if not upgrade or not str(upgrade).strip():
            findings.append(
                "426 response must name the protocol in an "
                "Upgrade header")
        if version == "1.1" and "upgrade" not in _connection_tokens(headers):
            findings.append(
                "426 over HTTP/1.1 must carry Connection: Upgrade")
    return findings


def validate_routes(routes: list[dict]) -> dict:
    per_route = {}
    for route in routes:
        findings = validate_route(route)
        if findings:
            per_route[route.get("name", "<unnamed>")] = findings
    return {"ok": not per_route, "findings": per_route}


def main(argv: list[str]) -> int:
    if len(argv) < 2:
        print("usage: http_upgrade_proxy_check.py <routes.json>")
        return 0
    with open(argv[1], encoding="utf-8") as handle:
        routes = json.load(handle)
    result = validate_routes(routes)
    print(json.dumps(result, indent=2, sort_keys=True))
    return 0 if result["ok"] else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
