#!/usr/bin/env python3
"""Wearable tile/complication presentation policy core (#22596).

Platform-neutral rules shared by a Wear OS Tile and a watchOS
complication that reopen one explicitly pinned checklist item: the
ambient/locked face shows a generic label only, the snapshot is
read-only and bounded, staleness and revocation never leak private
content, a stale tile cannot mutate, and a retained tile from a
revoked reader can at most trigger an authorization check.
"""

from __future__ import annotations

GENERIC_LABEL = "Checklist"
MAX_PAYLOAD_BYTES = 512
MAX_STALE_SECONDS = 86400


class TileError(ValueError):
    pass


def make_snapshot(item, now, ttl=3600):
    """Minimum read-only snapshot for the current user+device. Only the
    canonical id and a short label are carried; note bodies never are."""
    if not item.get("id") or not item.get("pinned_by_user"):
        raise TileError("only an explicitly user-pinned item may be tiled")
    if item.get("body") is not None:
        raise TileError("snapshot must not carry note body")
    if not (0 < ttl <= MAX_STALE_SECONDS):
        raise TileError("ttl out of bounds")
    snap = {
        "id": item["id"],
        "label": str(item.get("label", ""))[:40],
        "issued_at": now,
        "expires_at": now + ttl,
        "reader": item.get("reader", ""),
    }
    if len(repr(snap).encode()) > MAX_PAYLOAD_BYTES:
        raise TileError("snapshot exceeds payload bound")
    return snap


def face(snap, *, locked, now, revoked=False):
    """What the ambient face may show. Locked, stale or revoked faces
    collapse to the generic label with no item content."""
    if locked or revoked or now > snap["expires_at"]:
        return {
            "label": GENERIC_LABEL,
            "item_id": None,
            "stale": now > snap["expires_at"],
        }
    return {
        "label": snap["label"] or GENERIC_LABEL,
        "item_id": snap["id"],
        "stale": False,
    }


def tap(snap, *, now, authorized, revoked=False, mutation=False):
    """Resolve a tap. Never mutates; stale/revoked taps route to an
    authorization check at most, and only an authorized fresh tap
    opens the exact permitted item."""
    if mutation:
        return {"action": "refused", "reason": "tiles are read-only"}
    if revoked or not authorized:
        return {"action": "authorization_check", "item_id": snap["id"]}
    if now > snap["expires_at"]:
        return {"action": "refresh_then_check", "item_id": snap["id"]}
    return {"action": "open", "item_id": snap["id"], "target": "watch_or_paired_phone"}


def lifecycle_parity(wear, watchos):
    """Compare lifecycle guarantees; report matches and divergences so
    a simulated target is never silently claimed as on-wrist proof."""
    keys = sorted(set(wear) | set(watchos))
    return {
        "matching": [k for k in keys if wear.get(k) == watchos.get(k)],
        "diverging": [k for k in keys if wear.get(k) != watchos.get(k)],
        "simulated_only": [
            name
            for name, spec in (("wear", wear), ("watchos", watchos))
            if spec.get("evidence") == "simulated"
        ],
    }


def update_budget(scenario_updates, payload_bytes, *, max_updates=48):
    """Bound refresh cost over a fixed scenario (e.g. one day)."""
    if scenario_updates < 0 or payload_bytes < 0:
        raise TileError("negative budget input")
    return {
        "updates": scenario_updates,
        "bytes": scenario_updates * payload_bytes,
        "within_budget": scenario_updates <= max_updates
        and payload_bytes <= MAX_PAYLOAD_BYTES,
        "phone_fallback": True,
    }


def _self_check():
    snap = make_snapshot(
        {
            "id": "id://item/1",
            "label": "Milk",
            "pinned_by_user": True,
            "reader": "drewry",
        },
        0,
    )
    assert face(snap, locked=True, now=10)["label"] == GENERIC_LABEL
    assert face(snap, locked=False, now=10)["item_id"] == "id://item/1"
    assert tap(snap, now=10, authorized=True)["action"] == "open"
    assert tap(snap, now=10, authorized=False)["action"] == "authorization_check"
    print("wearable_tile_policy self-check ok")


if __name__ == "__main__":
    _self_check()
