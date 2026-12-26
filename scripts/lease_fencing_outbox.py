#!/usr/bin/env python3
"""Lease + fencing + transactional outbox reference model (#9209).

Pure model of the reliability core: atomic claims issue a lease token,
expiry, session id, and a monotonically increasing fencing counter so a
stale agent can never overwrite a newer claim. External writes go through
a durable outbox (pending / delivering / confirmed / retryable_failure /
conflict / terminal_failure) with stable operation ids and
verify-before-retry, so a retry never duplicates a remote effect. No
pretense that the local store and the remote share an atomic transaction:
intent is committed locally first, delivered and acknowledged later.
"""

from __future__ import annotations

import hashlib
import json
from dataclasses import dataclass, field

OUTBOX_STATES = (
    "pending",
    "delivering",
    "confirmed",
    "retryable_failure",
    "conflict",
    "terminal_failure",
)

# Legal outbox transitions. Confirmed and terminal_failure are final;
# conflict needs an operator decision, never an automatic retry.
_TRANSITIONS = {
    "pending": {"delivering"},
    "delivering": {"confirmed", "retryable_failure", "conflict", "terminal_failure"},
    "retryable_failure": {"delivering", "terminal_failure"},
    "conflict": {"terminal_failure"},
    "confirmed": set(),
    "terminal_failure": set(),
}


class LeaseError(Exception):
    pass


@dataclass
class Lease:
    item: str
    holder: str
    session_id: str
    token: str
    fence: int
    expires_at: float


@dataclass
class OutboxOp:
    op_id: str
    kind: str
    payload: dict
    expected_version: int
    state: str = "pending"
    remote_id: str | None = None
    attempts: int = 0


def _token(item: str, holder: str, fence: int) -> str:
    return hashlib.sha256(f"{item}\0{holder}\0{fence}".encode()).hexdigest()[:24]


@dataclass
class ClaimStore:
    """One authoritative local store: leases, fences, and the outbox."""

    leases: dict[str, Lease] = field(default_factory=dict)
    fences: dict[str, int] = field(default_factory=dict)
    outbox: dict[str, OutboxOp] = field(default_factory=dict)
    versions: dict[str, int] = field(default_factory=dict)

    def claim(
        self, item: str, holder: str, session_id: str, now: float, ttl: float
    ) -> Lease:
        if ttl <= 0:
            raise LeaseError("lease ttl must be positive")
        current = self.leases.get(item)
        if current is not None and current.expires_at > now:
            if current.holder == holder and current.session_id == session_id:
                current.expires_at = now + ttl  # renewal keeps the fence
                return current
            raise LeaseError(
                f"{item} is held by {current.holder} until {current.expires_at}"
            )
        # Fresh claim or takeover after expiry: the fence always advances,
        # so every token issued before this moment is stale forever.
        fence = self.fences.get(item, 0) + 1
        self.fences[item] = fence
        lease = Lease(
            item, holder, session_id, _token(item, holder, fence), fence, now + ttl
        )
        self.leases[item] = lease
        return lease

    def authorize(self, lease: Lease, now: float) -> None:
        current = self.leases.get(lease.item)
        if current is None or current.token != lease.token:
            raise LeaseError("stale lease token: a newer claim owns this item")
        if lease.expires_at <= now:
            raise LeaseError("lease expired; re-claim before writing")

    def release(self, lease: Lease) -> None:
        current = self.leases.get(lease.item)
        if current is not None and current.token == lease.token:
            del self.leases[lease.item]
        # Releasing with a stale token is a no-op, never an eviction of
        # the newer holder.

    def commit_with_outbox(
        self, lease: Lease, now: float, kind: str, payload: dict
    ) -> OutboxOp:
        """Atomically (locally) bump the item version and record intent."""
        self.authorize(lease, now)
        version = self.versions.get(lease.item, 0) + 1
        self.versions[lease.item] = version
        digest = hashlib.sha256(
            json.dumps([lease.item, kind, payload, version], sort_keys=True).encode()
        ).hexdigest()[:24]
        op = OutboxOp(
            op_id=f"op-{digest}",
            kind=kind,
            payload=dict(payload),
            expected_version=version,
        )
        if op.op_id in self.outbox:
            raise LeaseError("duplicate operation id: intent already recorded")
        self.outbox[op.op_id] = op
        return op

    def transition(
        self, op: OutboxOp, state: str, remote_id: str | None = None
    ) -> OutboxOp:
        if state not in _TRANSITIONS.get(op.state, set()):
            raise LeaseError(f"outbox {op.state} -> {state} is not a legal transition")
        op.state = state
        if state == "delivering":
            op.attempts += 1
        if remote_id is not None:
            op.remote_id = remote_id
        return op

    def deliver(self, op: OutboxOp, remote: dict) -> OutboxOp:
        """Verify-before-retry delivery against a remote effect log.

        If the stable operation id is already present remotely (a prior
        attempt landed but its acknowledgement was lost), confirm without
        re-applying: retries never duplicate the remote effect.
        """
        if op.state == "confirmed":
            return op
        if op.op_id in remote:
            if op.state == "pending":
                self.transition(op, "delivering")
            elif op.state == "retryable_failure":
                self.transition(op, "delivering")
            return self.transition(op, "confirmed", remote_id=remote[op.op_id])
        if op.state not in ("pending", "retryable_failure"):
            raise LeaseError(f"cannot deliver from state {op.state}")
        self.transition(op, "delivering")
        remote[op.op_id] = f"remote-{len(remote) + 1}"
        return self.transition(op, "confirmed", remote_id=remote[op.op_id])


def self_check() -> None:
    store = ClaimStore()
    a = store.claim("item-1", "agent-a", "sess-a", now=0.0, ttl=60.0)
    try:
        store.claim("item-1", "agent-b", "sess-b", now=10.0, ttl=60.0)
        raise AssertionError("second live claim must be refused")
    except LeaseError:
        pass
    b = store.claim("item-1", "agent-b", "sess-b", now=61.0, ttl=60.0)
    assert b.fence == a.fence + 1
    try:
        store.authorize(a, now=62.0)
        raise AssertionError("stale token must not authorize")
    except LeaseError:
        pass
    remote: dict = {}
    op = store.commit_with_outbox(b, now=62.0, kind="comment", payload={"n": 1})
    store.deliver(op, remote)
    store.deliver(op, remote)  # retry after lost ack: no duplicate effect
    assert len(remote) == 1 and op.state == "confirmed"
    print("lease_fencing_outbox self-check ok")


if __name__ == "__main__":
    self_check()
