#!/usr/bin/env python3
"""HTTP 414 URI Too Long conformance (#25951, RFC 9110 15.5.15).

Status selection is by *what* is too large: request-target -> 414,
header fields -> 431, content -> 413.  Clients must key on the
numeric code, never the reason phrase (legacy servers send
"Request-URI Too Long").  414 is heuristically cacheable
(RFC 9111 4.2.2); 413 and 431 are not.
"""

from __future__ import annotations

import re
from dataclasses import dataclass

# RFC 9111 section 4.2.2 heuristic-cacheable status codes.
HEURISTIC_CACHEABLE = frozenset(
    {200, 203, 204, 206, 300, 301, 308, 404, 405, 410, 414, 501}
)

_STATUS_LINE = re.compile(r"^HTTP/(\d+)\.(\d+) (\d{3})(?: (.*))?$")


@dataclass(frozen=True)
class Limits:
    max_uri_bytes: int = 8192
    max_header_bytes: int = 16384
    max_content_bytes: int = 1_048_576

    def __post_init__(self):
        if min(self.max_uri_bytes, self.max_header_bytes, self.max_content_bytes) <= 0:
            raise ValueError("limits must be positive")


def classify(uri_bytes: int, header_bytes: int, content_bytes: int,
             limits: Limits = Limits()) -> int | None:
    """None if within limits, else the distinct too-large status.

    The request-target is checked first: a proxy must not buffer an
    unbounded URI while deciding whether headers also overflow.
    """
    if uri_bytes > limits.max_uri_bytes:
        return 414
    if header_bytes > limits.max_header_bytes:
        return 431
    if content_bytes > limits.max_content_bytes:
        return 413
    return None


def parse_status_line(line: str) -> int:
    """Numeric status from a status line; reason phrase is ignored."""
    match = _STATUS_LINE.match(line.strip())
    if not match:
        raise ValueError(f"malformed status line: {line!r}")
    return int(match.group(3))


def cacheable(status: int, headers: dict[str, str] | None = None) -> bool:
    """Heuristic cacheability, with explicit directives winning."""
    directives = ""
    for name, value in (headers or {}).items():
        if name.lower() == "cache-control":
            directives = value.lower()
    if "no-store" in directives or "private" in directives:
        return False
    if "max-age" in directives or "s-maxage" in directives:
        return True
    return status in HEURISTIC_CACHEABLE
