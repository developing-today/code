#!/usr/bin/env python3
"""Writer-of-record lease policy core (#12831).

Per-board lease row {board_id, writer, epoch, heartbeat_at}.  Two
writers can never both mutate a board: the non-record writer
aborts at its lease check, and a mid-run flip stops the running
writer at its next epoch re-check before a mutation batch.  The
laptop reconcile guard reads the same row: writer=hosted means
read-only verifier mode (drift reports still produced).  Pure
decision core; ReconcileDO / flip execution stay with the umbrella.
"""

from __future__ import annotations

from dataclasses import dataclass, replace

WRITERS = frozenset({"hosted", "laptop"})
HEARTBEAT_STALE_S = 300


@dataclass(frozen=True)
class Lease:
    board_id: str
    writer: str
    epoch: int
    heartbeat_at: int


def validate(lease: Lease) -> list:
    findings = []
    if not lease.board_id:
        findings.append("board_id required")
    if lease.writer not in WRITERS:
        findings.append(f"unknown writer: {lease.writer!r}")
    if lease.epoch < 1:
        findings.append("epoch must start at 1")
    if lease.heartbeat_at < 0:
        findings.append("heartbeat_at must be non-negative")
    return findings


def may_mutate(lease: Lease, writer: str, epoch_seen: int) -> bool:
    """Epoch re-check before each mutation batch."""
    return not validate(lease) and lease.writer == writer and lease.epoch == epoch_seen


def flip(lease: Lease, to_writer: str, now: int) -> Lease:
    """Flip/rollback always advances the epoch, stopping the old
    writer at its next re-check even if it never saw the flip."""
    if to_writer not in WRITERS:
        raise ValueError(f"unknown writer: {to_writer!r}")
    if to_writer == lease.writer:
        raise ValueError("flip to the current writer is not a flip")
    return replace(lease, writer=to_writer, epoch=lease.epoch + 1, heartbeat_at=now)


def heartbeat(lease: Lease, writer: str, epoch_seen: int, now: int) -> Lease:
    if not may_mutate(lease, writer, epoch_seen):
        raise PermissionError("non-record writer cannot heartbeat the lease")
    if now < lease.heartbeat_at:
        raise ValueError("heartbeat clock moved backwards")
    return replace(lease, heartbeat_at=now)


def takeover_allowed(lease: Lease, now: int, stale_s: int = HEARTBEAT_STALE_S) -> bool:
    """A silent record writer may be taken over only once its
    heartbeat is stale; a live writer is never pre-empted."""
    return now - lease.heartbeat_at > stale_s


def laptop_mode(lease: Lease) -> str:
    """Laptop startup lease guard."""
    return "read-only-verifier" if lease.writer == "hosted" else "writer"


def provenance_finding(lease: Lease, mutation_writer: str, mutation_epoch: int):
    """A write from a non-record writer is detectable via Metadata
    provenance: returns a finding string, or None when clean."""
    if mutation_writer != lease.writer:
        return (
            f"board {lease.board_id}: mutation by non-record writer "
            f"{mutation_writer!r} (record: {lease.writer!r})"
        )
    if mutation_epoch != lease.epoch:
        return (
            f"board {lease.board_id}: mutation at stale epoch "
            f"{mutation_epoch} (record epoch {lease.epoch})"
        )
    return None


def _self_check() -> None:
    lease = Lease("sat-1", "laptop", 1, 1000)
    assert may_mutate(lease, "laptop", 1)
    flipped = flip(lease, "hosted", 1100)
    assert not may_mutate(flipped, "laptop", 1)
    assert laptop_mode(flipped) == "read-only-verifier"
    print("writer_lease_policy self-check ok")


if __name__ == "__main__":
    _self_check()
