"""Cargo Registry Web API contract checks (#27154).

Oracle: the Cargo registry web API as documented in the Cargo book
("Registry Web API"): publish framing is two unsigned 32-bit
little-endian length prefixes (metadata JSON, then the .crate file),
yank/unyank answer {"ok": true}, search is unauthenticated while
publish/yank/owners require the raw token in the Authorization header
(no Bearer scheme).
"""

import struct

_MAX_LEN = 0xFFFFFFFF

# endpoint -> authentication required
ENDPOINTS = {
    "search": False,
    "publish": True,
    "yank": True,
    "unyank": True,
    "owners": True,
}


def frame_publish(metadata, crate):
    """Build the PUT /api/v1/crates/new body."""
    for part in (metadata, crate):
        if not isinstance(part, (bytes, bytearray)):
            raise TypeError("metadata and crate must be bytes")
        if len(part) > _MAX_LEN:
            raise ValueError("part exceeds 32-bit length prefix")
    return (
        struct.pack("<I", len(metadata))
        + bytes(metadata)
        + struct.pack("<I", len(crate))
        + bytes(crate)
    )


def parse_publish_frame(data):
    """Parse a publish body, rejecting truncation and trailing bytes."""
    if not isinstance(data, (bytes, bytearray)):
        raise TypeError("data must be bytes")
    offset = 0
    parts = []
    for _ in range(2):
        if len(data) - offset < 4:
            raise ValueError("truncated length prefix")
        (length,) = struct.unpack_from("<I", data, offset)
        offset += 4
        if len(data) - offset < length:
            raise ValueError("truncated part body")
        parts.append(bytes(data[offset : offset + length]))
        offset += length
    if offset != len(data):
        raise ValueError("trailing bytes after publish frame")
    return parts[0], parts[1]


def check_ok_response(obj):
    """Yank/unyank success body is exactly {"ok": true}."""
    if not isinstance(obj, dict):
        return ["response must be a JSON object"]
    if obj.get("ok") is not True:
        return ['response must carry "ok": true']
    return []


def check_request(endpoint, authorization=None):
    """Enforce the auth distinction between registry endpoints."""
    if endpoint not in ENDPOINTS:
        return [f"unknown endpoint {endpoint!r}"]
    if not ENDPOINTS[endpoint]:
        return []
    if not authorization or not isinstance(authorization, str):
        return [f"{endpoint} requires an Authorization token"]
    if authorization.lower().startswith("bearer "):
        return [
            "Cargo registry Authorization carries the raw token, not a Bearer scheme"
        ]
    return []
