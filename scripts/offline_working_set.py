#!/usr/bin/env python3
"""Bounded offline working-set readiness core (#21852 slice).

An app declares a bounded working set (members with byte sizes, a
byte/item budget, an expiry). The readiness planner classifies each
member ready / missing / denied / over-budget deterministically,
never leaking private metadata for denied members (no title, no
size, no existence hint beyond the opaque id the requester already
named). Eviction and grant expiry change readiness deterministically;
reconnect reconciliation emits zero unsolicited external effects —
only separately authorized explicit actions leave the device.
"""

from __future__ import annotations

from dataclasses import dataclass, field


class WorkingSetError(ValueError):
    pass


@dataclass
class Member:
    object_id: str
    size_bytes: int
    title: str = ""  # private metadata; never shown when denied
    authorized: bool = True
    present_locally: bool = False
    verified: bool = False  # local copy digest-verified


@dataclass
class WorkingSet:
    members: list
    byte_budget: int
    item_budget: int
    expires_at: int  # epoch seconds

    def __post_init__(self):
        self.validate_budgets()
        ids = [m.object_id for m in self.members]
        if len(ids) != len(set(ids)):
            raise WorkingSetError("duplicate member ids")

    def validate_budgets(self):
        for budget in (self.byte_budget, self.item_budget):
            if type(budget) is not int or budget <= 0:
                raise WorkingSetError("budgets must be positive integers")


def plan_readiness(ws: WorkingSet, now: int) -> dict:
    """Classify members in declaration order. Budget is consumed by
    authorized members in order; items that do not fit consume nothing.
    Denied members consume no budget and leak nothing but their
    already-known id."""
    ws.validate_budgets()
    if type(now) is not int or type(ws.expires_at) is not int:
        raise WorkingSetError("readiness timestamps must be integer epoch seconds")
    expired = now >= ws.expires_at
    rows = []
    used_bytes = 0
    used_items = 0
    for m in ws.members:
        if m.authorized is not True:
            rows.append({"id": m.object_id, "state": "denied"})
            continue
        if type(m.size_bytes) is not int or m.size_bytes < 0:
            raise WorkingSetError(
                "authorized member size must be a nonnegative integer"
            )
        if used_items >= ws.item_budget or used_bytes + m.size_bytes > ws.byte_budget:
            rows.append(
                {"id": m.object_id, "state": "over-budget", "size_bytes": m.size_bytes}
            )
            continue
        used_items += 1
        used_bytes += m.size_bytes
        if expired:
            state = "missing"  # grant expired: local copy no longer usable
        elif m.present_locally is True and m.verified is True:
            state = "ready"
        else:
            state = "missing"
        rows.append({"id": m.object_id, "state": state, "size_bytes": m.size_bytes})
    return {
        "rows": rows,
        "used_bytes": used_bytes,
        "used_items": used_items,
        "byte_budget": ws.byte_budget,
        "item_budget": ws.item_budget,
        "expired": expired,
        "ready": sum(1 for r in rows if r["state"] == "ready"),
    }


def apply_eviction(ws: WorkingSet, evicted_ids) -> WorkingSet:
    """Device eviction: named members lose local presence. Returns a
    new set; readiness re-plans deterministically from it."""
    evicted = set(evicted_ids)
    members = [
        Member(
            m.object_id,
            m.size_bytes,
            m.title,
            m.authorized,
            m.present_locally is True and m.object_id not in evicted,
            m.verified is True and m.object_id not in evicted,
        )
        for m in ws.members
    ]
    return WorkingSet(members, ws.byte_budget, ws.item_budget, ws.expires_at)


@dataclass
class Reconciler:
    """Reconnect reconciliation: local drafts merge back, but no
    external effect fires unless separately authorized. Repeated
    connectivity flaps are idempotent."""

    pending_drafts: dict = field(default_factory=dict)
    authorized_actions: list = field(default_factory=list)
    effects: list = field(default_factory=list)

    def reconnect(self) -> dict:
        merged = sorted(self.pending_drafts)
        self.pending_drafts.clear()
        # Drafts reconcile locally; nothing external is emitted here.
        return {"merged_drafts": merged, "external_effects": []}

    def run_authorized_action(self, action: str, authorized: bool) -> bool:
        if not authorized:
            return False
        self.effects.append(action)
        return True


def self_check() -> None:
    ws = WorkingSet(
        members=[
            Member("a", 100, "Alpha", True, True, True),
            Member("b", 100, "Secret", False, True, True),
            Member("c", 100, "Gamma", True, False, False),
            Member("d", 100, "Delta", True, True, True),
        ],
        byte_budget=250,
        item_budget=10,
        expires_at=2000,
    )
    plan = plan_readiness(ws, now=1000)
    states = {r["id"]: r["state"] for r in plan["rows"]}
    assert states == {"a": "ready", "b": "denied", "c": "missing", "d": "over-budget"}
    denied = next(r for r in plan["rows"] if r["state"] == "denied")
    assert set(denied) == {"id", "state"}  # no metadata leakage
    evicted = apply_eviction(ws, ["a"])
    assert plan_readiness(evicted, 1000)["rows"][0]["state"] == "missing"
    assert plan_readiness(ws, now=2000)["expired"] is True
    rec = Reconciler(pending_drafts={"a": "edit"})
    assert rec.reconnect()["external_effects"] == []
    assert rec.reconnect()["external_effects"] == []  # flap-idempotent
    print("offline_working_set self-check ok")


if __name__ == "__main__":
    self_check()
