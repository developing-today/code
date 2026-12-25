#!/usr/bin/env python3
"""RFC 9266 tls-exporter channel binding checks (#24733).

The ``tls-exporter`` binding derives exactly 32 bytes with the
label ``EXPORTER-Channel-Binding`` and a zero-length context.
Legacy TLS without RFC 7627 extended master secret must not be
used for channel binding: the exporter secret is not bound to the
handshake transcript there.
"""

from __future__ import annotations

LABEL = "EXPORTER-Channel-Binding"
LENGTH = 32
_VERSIONS = {"1.0": (1, 0), "1.1": (1, 1), "1.2": (1, 2), "1.3": (1, 3)}


class ChannelBindingError(ValueError):
    pass


def exporter_parameters() -> dict:
    """The exact RFC 9266 exporter derivation parameters."""
    return {"label": LABEL, "context": b"", "length": LENGTH}


def validate_tls_exporter(
    *,
    tls_version: str,
    label: str = LABEL,
    context: bytes = b"",
    length: int = LENGTH,
    extended_master_secret: bool = False,
) -> dict:
    """Validate one tls-exporter derivation; return its parameters."""
    if tls_version not in _VERSIONS:
        raise ChannelBindingError(f"unknown TLS version {tls_version!r}")
    if label != LABEL:
        raise ChannelBindingError(f"label must be {LABEL!r}, got {label!r}")
    if context != b"":
        raise ChannelBindingError("context must be zero-length")
    if length != LENGTH:
        raise ChannelBindingError(f"exporter length must be {LENGTH}, got {length}")
    if _VERSIONS[tls_version] < (1, 3) and not extended_master_secret:
        raise ChannelBindingError(
            "legacy TLS without RFC 7627 extended master secret "
            "must not use tls-exporter channel binding"
        )
    return exporter_parameters()


def check_binding_value(value: object) -> bytes:
    """A presented binding value is exactly the 32 exporter bytes."""
    if not isinstance(value, (bytes, bytearray)) or len(value) != LENGTH:
        raise ChannelBindingError(f"channel binding must be {LENGTH} bytes")
    return bytes(value)
