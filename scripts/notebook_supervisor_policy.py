#!/usr/bin/env python3
"""Notebook sync supervisor policy core (#22798).

Pure rules for keeping an active notebook usable across primary
loss, peer sync and automatic return: replication permission is
never inferred from reachability, at most one sync per document,
bounded backoff with deterministic jitter, flap damping, edits
persist before sending, unknown outcomes reconcile before retry, a
refusal or changed grant stops automatic sharing, and a late
old-route completion never advances the wrong destination's cursor.
"""

from __future__ import annotations

import hashlib

MAX_BACKOFF_SECONDS = 300
FLAP_WINDOW_SECONDS = 120
MAX_SWITCHES_IN_WINDOW = 3


class SupervisorError(ValueError):
    pass


def choose_route(*, primary_up, allowed_replicas, reachable):
    """Default local-only during a primary interruption unless the
    user explicitly allowed a replica; reachability alone grants
    nothing."""
    if primary_up:
        return {"route": "primary", "confirmed": "server"}
    for replica in allowed_replicas or []:
        if replica in (reachable or []):
            return {"route": replica, "confirmed": "peer"}
    return {"route": "local_only", "confirmed": "local"}


def backoff(attempt, seed="notebook"):
    """Bounded exponential backoff with deterministic jitter in
    [0, base/2], so tests and restarts agree."""
    if attempt < 0:
        raise SupervisorError("attempt must be non-negative")
    base = min(2**attempt, MAX_BACKOFF_SECONDS)
    digest = hashlib.sha256(f"{seed}:{attempt}".encode()).digest()
    jitter = int.from_bytes(digest[:2], "big") % (base // 2 + 1)
    return min(base + jitter, MAX_BACKOFF_SECONDS)


class Supervisor:
    def __init__(self, document):
        self.document = document
        self.route = "primary"
        self._syncing = False
        self._switches = []  # timestamps of route switches
        self.grant_ok = True
        self.cursors = {}  # route -> cursor
        self.pending = []  # persisted, unsent edit ids
        self.conflicts = []

    def begin_sync(self):
        if not self.grant_ok:
            raise SupervisorError("grant refused/changed: sharing stopped")
        if self._syncing:
            raise SupervisorError("one sync per document at a time")
        self._syncing = True

    def end_sync(self):
        self._syncing = False

    def persist_edit(self, edit_id):
        """Edits persist locally before any send is attempted."""
        if edit_id not in self.pending:
            self.pending.append(edit_id)
        return list(self.pending)

    def switch_route(self, route, now, *, acknowledged):
        """Explicit route change only at an acknowledged boundary;
        flapping routes are damped instead of chased."""
        if not acknowledged:
            raise SupervisorError("route change needs acknowledged boundary")
        recent = [t for t in self._switches if now - t < FLAP_WINDOW_SECONDS]
        if len(recent) >= MAX_SWITCHES_IN_WINDOW and route != "local_only":
            return {"switched": False, "reason": "flap_damped", "route": self.route}
        self._switches = recent + [now]
        self.route = route
        return {"switched": True, "route": route}

    def resolve_unknown(self, edit_id, *, reconciled):
        """After local save / remote accept without reply, reconcile
        on an authorized route before any retry."""
        if edit_id not in self.pending:
            return {"action": "already_resolved"}
        if not reconciled:
            return {"action": "reconcile_first", "edit_id": edit_id}
        self.pending.remove(edit_id)
        return {"action": "resolved", "edit_id": edit_id}

    def grant_changed(self):
        self.grant_ok = False
        self._syncing = False

    def complete(self, route, cursor):
        """A late completion from an old route must not advance the
        current destination's cursor."""
        if route != self.route:
            return {
                "advanced": False,
                "reason": "stale_route",
                "cursor": self.cursors.get(self.route),
            }
        self.cursors[route] = max(cursor, self.cursors.get(route, 0))
        return {"advanced": True, "cursor": self.cursors[route]}

    def status(self):
        return {
            "document": self.document,
            "route": self.route,
            "local_pending": len(self.pending),
            "conflicts": list(self.conflicts),
            "sharing": self.grant_ok,
        }


def _self_check():
    assert (
        choose_route(primary_up=False, allowed_replicas=[], reachable=["peer1"])[
            "route"
        ]
        == "local_only"
    )
    assert backoff(0) <= backoff(10) <= MAX_BACKOFF_SECONDS
    s = Supervisor("doc1")
    s.persist_edit("e1")
    assert s.resolve_unknown("e1", reconciled=False)["action"] == "reconcile_first"
    print("notebook_supervisor_policy self-check ok")


if __name__ == "__main__":
    _self_check()
