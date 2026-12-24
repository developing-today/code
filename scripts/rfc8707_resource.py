#!/usr/bin/env python3
"""RFC 8707 resource indicators and strict audience checks (#24665).

Token requests name the target resource with an absolute URI; an
unknown, malformed, or multi-resource request is ``invalid_target``.
Downstream, a resource server accepts a token only when ``aud`` is
exactly its own resource URI -- a list that merely contains it is
not single-audience and is refused.
"""

from __future__ import annotations

import re
from urllib.parse import urlsplit

_SCHEME = re.compile(r"^[a-z][a-z0-9+.-]*$")
_DEFAULT_PORTS = {"https": 443, "http": 80}


class ResourceError(ValueError):
    """Carries the OAuth error code for the refusal."""

    def __init__(self, message: str, error: str = "invalid_target") -> None:
        super().__init__(message)
        self.error = error


def canonical_resource(value: object) -> str:
    """Validate and canonicalize one resource indicator URI."""
    if not isinstance(value, str) or not value:
        raise ResourceError("resource must be a non-empty absolute URI")
    if any(ord(c) <= 0x20 or ord(c) == 0x7F for c in value):
        raise ResourceError("resource must not contain whitespace or controls")
    parts = urlsplit(value)
    scheme = parts.scheme.lower()
    if not _SCHEME.match(scheme):
        raise ResourceError("resource must be an absolute URI with a scheme")
    if parts.fragment:
        raise ResourceError("resource must not carry a fragment")
    if parts.username or parts.password:
        raise ResourceError("resource must not carry userinfo")
    host = parts.hostname
    if scheme in _DEFAULT_PORTS and not host:
        raise ResourceError("http(s) resource must name a host")
    try:
        port = parts.port
    except ValueError as exc:
        raise ResourceError("resource port is invalid") from exc
    netloc = ""
    if host:
        netloc = host.lower()
        if ":" in netloc and not netloc.startswith("["):
            netloc = f"[{netloc}]"
        if port is not None and _DEFAULT_PORTS.get(scheme) != port:
            netloc = f"{netloc}:{port}"
    path = parts.path or ""
    # A bare origin and the same origin with "/" are one resource.
    if netloc and path == "/":
        path = ""
    query = f"?{parts.query}" if parts.query else ""
    return f"{scheme}://{netloc}{path}{query}" if netloc else f"{scheme}:{path}{query}"


def validate_token_request(resources: object, registered: object) -> str:
    """Resolve a token request's resource parameter to one target.

    ``resources`` is the raw parameter (string, list, or absent);
    ``registered`` is the set of resource URIs this server issues
    tokens for. Multi-resource and unknown targets are refused.
    """
    known = {canonical_resource(r) for r in registered}  # type: ignore[union-attr]
    if resources is None:
        if len(known) == 1:
            return next(iter(known))
        raise ResourceError("resource is required when several are registered")
    values = [resources] if isinstance(resources, str) else resources
    if not isinstance(values, (list, tuple)) or not values:
        raise ResourceError("resource must name exactly one target")
    canonical = [canonical_resource(v) for v in values]
    if len(set(canonical)) != 1:
        raise ResourceError("multi-resource requests are not accepted")
    target = canonical[0]
    if target not in known:
        raise ResourceError(f"unknown resource {target}")
    return target


def validate_audience(aud: object, self_resource_uri: str) -> str:
    """Strict single-audience check for a resource server."""
    mine = canonical_resource(self_resource_uri)
    if isinstance(aud, str):
        presented = [aud]
    elif isinstance(aud, (list, tuple)):
        presented = list(aud)
    else:
        raise ResourceError(
            "aud must be a string or a single-entry list", "invalid_token"
        )
    if len(presented) != 1:
        raise ResourceError("aud must name exactly one audience", "invalid_token")
    try:
        theirs = canonical_resource(presented[0])
    except ResourceError as exc:
        raise ResourceError(str(exc), "invalid_token") from exc
    if theirs != mine:
        raise ResourceError("aud does not match this resource", "invalid_token")
    return mine
