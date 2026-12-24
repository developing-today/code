#!/usr/bin/env python3
"""Jurisdiction-aware hosted-store selection (code#5523 slice).

Design #2283 scopes per-user hosted stores by jurisdiction.  This
pure core is the selection rule the pkgs/id wiring must honour: a
store is selected only for its own jurisdiction, a wrong-jurisdiction
request is denied (never silently rerouted to a nearer store), an
unknown jurisdiction fails closed, and one user's store is never
selected for another user.  Wiring into pkgs/id stays with #5523.
"""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class Store:
    store_id: str
    user_id: str
    jurisdiction: str

    def __post_init__(self) -> None:
        if not self.store_id or not self.user_id:
            raise ValueError("store needs store_id and user_id")
        if not self.jurisdiction or self.jurisdiction.strip() != self.jurisdiction:
            raise ValueError(f"{self.store_id}: jurisdiction must be a clean code")


def select(stores: list[Store], *, user_id: str, jurisdiction: str | None) -> dict:
    """Return the selection verdict for one hosted-store request."""
    if not jurisdiction:
        # Unknown jurisdiction fails closed; it is not a wildcard.
        return {"decision": "deny", "reason": "unknown-jurisdiction", "store_id": None}
    mine = [s for s in stores if s.user_id == user_id]
    if not mine:
        return {"decision": "deny", "reason": "no-store-for-user", "store_id": None}
    exact = [s for s in mine if s.jurisdiction == jurisdiction]
    if len(exact) == 1:
        return {
            "decision": "allow",
            "reason": "exact-jurisdiction",
            "store_id": exact[0].store_id,
        }
    if len(exact) > 1:
        # Ambiguity is a data bug, not a coin flip.
        return {"decision": "deny", "reason": "ambiguous-stores", "store_id": None}
    return {"decision": "deny", "reason": "wrong-jurisdiction", "store_id": None}
