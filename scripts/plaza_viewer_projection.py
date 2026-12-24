#!/usr/bin/env python3
"""Plaza ABI v2 per-viewer projection core (#21985 slice).

Pure decisions: Viewer parsing (Seat | Role | Spectator | PublicArchive),
ABI negotiation (v2 entrypoints only when both sides offer v2), opaque
Secret redaction, and visibility filtering so spectator/public projections
can never carry private or secret records. The roc-world wiring stays on
the umbrella.
"""
from __future__ import annotations

import json
import sys

VIEWER_KINDS = ("seat", "role", "spectator", "public-archive")
VISIBILITIES = ("public", "role", "seat", "secret")


def parse_viewer(spec) -> dict:
    if isinstance(spec, str):
        if spec in ("spectator", "public-archive"):
            return {"kind": spec}
        raise ValueError(f"unknown viewer: {spec!r}")
    if isinstance(spec, dict) and len(spec) == 1:
        (kind, ident), = spec.items()
        if kind in ("seat", "role") and isinstance(ident, str) and ident:
            return {"kind": kind, "id": ident}
    raise ValueError(f"unknown viewer: {spec!r}")


def negotiate(host_versions, guest_versions) -> int:
    """Highest mutually offered ABI version; v1 is the floor, never below."""
    common = set(host_versions) & set(guest_versions)
    return max(common) if common else 1


def entrypoints(version: int) -> tuple:
    base = ("view", "layout", "records")
    if version >= 2:
        return base + ("view_for", "layout_for", "records_for")
    return base


class Secret:
    """Opaque wrapper: value is unreachable via repr/str/JSON by construction."""

    __slots__ = ("_value",)

    def __init__(self, value):
        self._value = value

    def __repr__(self) -> str:
        return "Secret(<redacted>)"

    __str__ = __repr__

    def reveal_for(self, viewer: dict, owner_seat: str):
        """Only the owning seat may unwrap; every other viewer is refused."""
        if viewer.get("kind") == "seat" and viewer.get("id") == owner_seat:
            return self._value
        raise PermissionError("secret is seat-private")


def visible_to(record: dict, viewer: dict) -> bool:
    vis = record.get("visibility", "public")
    if vis not in VISIBILITIES:
        raise ValueError(f"unknown visibility: {vis!r}")
    if vis == "public":
        return True
    if vis == "secret":
        return (viewer["kind"] == "seat"
                and viewer.get("id") == record.get("owner"))
    if vis == "seat":
        return (viewer["kind"] == "seat"
                and viewer.get("id") == record.get("owner"))
    # role
    return viewer["kind"] == "role" and viewer.get("id") == record.get("role")


def project(records, viewer_spec) -> list:
    viewer = parse_viewer(viewer_spec)
    return [r for r in records if visible_to(r, viewer)]


def render_cache_key(tick: int, viewer_spec) -> tuple:
    """Spectator/public views render once per tick; seat/role are per-viewer."""
    viewer = parse_viewer(viewer_spec)
    if viewer["kind"] in ("spectator", "public-archive"):
        return (tick, viewer["kind"])
    return (tick, viewer["kind"], viewer["id"])


def self_check() -> dict:
    recs = [{"id": 1, "visibility": "public"},
            {"id": 2, "visibility": "secret", "owner": "a"},
            {"id": 3, "visibility": "role", "role": "gm"}]
    assert [r["id"] for r in project(recs, "spectator")] == [1]
    assert [r["id"] for r in project(recs, {"seat": "a"})] == [1, 2]
    assert negotiate([1, 2], [2, 3]) == 2 and negotiate([1], [2]) == 1
    assert "hunter2" not in repr(Secret("hunter2"))
    return {"ok": True}


if __name__ == "__main__":
    print(json.dumps(self_check()))
    sys.exit(0)
