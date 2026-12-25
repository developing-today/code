#!/usr/bin/env python3
"""Well-known URI tenant-isolation guard (#25352).

RFC 8615 reserves the root ``/.well-known/`` prefix for
origin-wide metadata.  In a multi-tenant edge router that
prefix is origin-owned: no tenant route, upload, or rewrite
may claim, shadow, or collide with it, suffixes must be
registered (or carry a documented exception), and path
normalisation tricks (dot segments, encoded separators,
case folding) must not smuggle a tenant route into the
reserved space.  Pure decision core; live router wiring
stays with the umbrella.
"""

from __future__ import annotations

import re
from dataclasses import dataclass
from urllib.parse import unquote

PREFIX = "/.well-known/"
# Registered suffixes may be dotted filenames (security.txt).
_SUFFIX = re.compile(r"^[a-z0-9][a-z0-9-]*(\.[a-z0-9][a-z0-9-]*)*$")


@dataclass(frozen=True)
class Route:
    route_id: str
    path: str
    owner: str = "origin"  # "origin" | "tenant"
    tenant_id: str = ""
    suffix_registered: bool = True
    exception_documented: bool = False
    tenant_uploadable: bool = False
    overrides_origin_metadata: bool = False


def _normalised(path: str) -> str:
    # Decode percent-escapes repeatedly so %252e%252e cannot
    # hide a dot segment from a single decode pass.
    out = path
    for _ in range(3):
        decoded = unquote(out)
        if decoded == out:
            break
        out = decoded
    return out.replace("\\", "/")


def validate(routes) -> list:
    findings = []
    claimed = {}
    for route in routes:
        path = _normalised(route.path)
        segments = path.split("/")
        if ".." in segments or "." in segments[1:]:
            findings.append(
                f"{route.route_id}: dot segments in {route.path!r} "
                f"can normalise into the reserved prefix"
            )
            continue
        lowered = path.lower()
        touches = PREFIX in lowered or lowered.rstrip("/") == "/.well-known"
        if not touches:
            continue
        if not lowered.startswith(PREFIX):
            findings.append(
                f"{route.route_id}: /.well-known/ is root-only "
                f"(RFC 8615); nested {route.path!r} collides with "
                f"origin-wide metadata semantics"
            )
            continue
        suffix = path[len(PREFIX) :].split("/")[0]
        if not _SUFFIX.match(suffix):
            findings.append(
                f"{route.route_id}: well-known suffix {suffix!r} "
                f"must be a single lowercase registered token"
            )
        if route.owner != "origin":
            findings.append(
                f"{route.route_id}: /.well-known/{suffix} is "
                f"origin-owned; tenant {route.tenant_id or '?'} "
                f"may not claim origin-wide metadata"
            )
        if route.tenant_uploadable:
            findings.append(
                f"{route.route_id}: unprivileged uploads must "
                f"never write under /.well-known/"
            )
        if route.overrides_origin_metadata:
            findings.append(
                f"{route.route_id}: route shadows existing "
                f"origin metadata at /.well-known/{suffix}"
            )
        if not route.suffix_registered and not route.exception_documented:
            findings.append(
                f"{route.route_id}: suffix {suffix!r} is not an "
                f"IANA-registered well-known suffix and carries "
                f"no documented exception"
            )
        prior = claimed.setdefault(suffix, route.route_id)
        if prior != route.route_id:
            findings.append(
                f"{route.route_id}: /.well-known/{suffix} already "
                f"claimed by {prior}; duplicate registration"
            )
    return findings


def _self_check() -> None:
    ok = [
        Route("r1", "/.well-known/security.txt"),
        Route("r2", "/tenant/app", owner="tenant", tenant_id="t1"),
    ]
    assert validate(ok) == []
    assert validate([Route("r3", "/t/.well-known/x", owner="tenant")])
    assert validate([Route("r4", "/.well-known/x", owner="tenant", tenant_id="t1")])
    print("well_known_tenant_isolation_guard self-check ok")


if __name__ == "__main__":
    _self_check()
