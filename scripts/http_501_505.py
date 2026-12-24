#!/usr/bin/env python3
"""HTTP 501 vs 405 and 505 conformance (#25893, RFC 9110 15.6).

An unrecognized method is 501 Not Implemented; a recognized method
that the target resource does not allow is 405 with ``Allow``.
An unsupported major HTTP version is 505, with a diagnostic naming
the supported versions.  501 and 405 are heuristically cacheable
(RFC 9111 4.2.2); 505 is not.
"""

from __future__ import annotations

import re

KNOWN_METHODS = frozenset(
    {
        "GET",
        "HEAD",
        "POST",
        "PUT",
        "DELETE",
        "CONNECT",
        "OPTIONS",
        "TRACE",
        "PATCH",
    }
)
HEURISTIC_CACHEABLE = frozenset(
    {200, 203, 204, 206, 300, 301, 308, 404, 405, 410, 414, 501}
)
SUPPORTED_VERSIONS = ("HTTP/1.0", "HTTP/1.1")
_TOKEN = re.compile(r"^[!#$%&'*+\-.^_`|~0-9A-Za-z]+$")
_VERSION = re.compile(r"^HTTP/(\d+)\.(\d+)$")


def classify_method(
    method: str, implemented: set[str], allowed: set[str]
) -> dict | None:
    """None if dispatchable, else the error response description."""
    if not _TOKEN.match(method or ""):
        return {"status": 400, "reason": "method is not a valid token"}
    if method not in KNOWN_METHODS or method not in implemented:
        return {"status": 501, "reason": f"method {method} not implemented"}
    if method not in allowed:
        return {
            "status": 405,
            "reason": f"method {method} not allowed for this resource",
            "allow": ", ".join(sorted(allowed)),
        }
    return None


def classify_version(version: str) -> dict | None:
    """None for HTTP/1.x, else 505 (or 400 for a malformed version)."""
    match = _VERSION.match(version or "")
    if not match:
        return {"status": 400, "reason": "malformed HTTP version"}
    major = int(match.group(1))
    if major == 1:
        return None
    return {
        "status": 505,
        "reason": f"HTTP major version {major} not supported",
        "supported": ", ".join(SUPPORTED_VERSIONS),
    }


def cacheable(status: int) -> bool:
    return status in HEURISTIC_CACHEABLE
