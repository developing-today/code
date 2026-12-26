#!/usr/bin/env python3
"""Offline-first merge determinism + tentative/committed guard (#25650).

Merge/replay handlers in a local-first store must be pure
deterministic functions of persisted state and payload: wall-clock,
RNG, or I/O inside a handler makes replicas diverge on replay.
Tentative local writes must stay visibly tentative until the commit
watermark (stability frontier) covers them; serving a tentative
write as committed is the other classic local-first defect.  This
module lints handler source for the forbidden inputs and models the
store invariant: deterministic replay order (lamport, actor, op id),
idempotent re-delivery, and a monotone commit watermark.
"""

from __future__ import annotations

import re
from dataclasses import dataclass

_FORBIDDEN = (
    (
        re.compile(
            r"\bSystemTime::now\b|\bInstant::now\b|"
            r"\bDate\.now\b|\btime\.time\s*\(|"
            r"\bdatetime\.now\s*\("
        ),
        "wall-clock read",
    ),
    (
        re.compile(
            r"\bthread_rng\b|\brand::|\bMath\.random\b|"
            r"\brandom\.\w+\s*\(|\buuid::Uuid::new_v4\b"
        ),
        "RNG / random id",
    ),
    (
        re.compile(
            r"\bstd::fs\b|\bFile::open\b|\bTcpStream\b|"
            r"\breqwest\b|\bfetch\s*\(|\bopen\s*\(|"
            r"\bos\.environ\b|\bstd::env\b"
        ),
        "I/O or environment read",
    ),
)


class DeterminismError(ValueError):
    pass


def lint_handler_source(source: str) -> list[str]:
    """Flag non-deterministic inputs inside merge/replay handlers."""
    findings = []
    for lineno, line in enumerate(source.splitlines(), 1):
        for pattern, label in _FORBIDDEN:
            if pattern.search(line):
                findings.append(
                    f"line {lineno}: {label} in merge/replay "
                    "handler; handlers must be pure functions of "
                    "persisted state and payload"
                )
    return findings


@dataclass(frozen=True)
class Op:
    op_id: str
    actor: str
    lamport: int
    key: str
    value: str

    def order_key(self):
        return (self.lamport, self.actor, self.op_id)


class OfflineStore:
    """Tentative writes + monotone commit watermark.

    committed_view() only ever exposes ops at or below the
    watermark; tentative_view() overlays the rest and is labelled
    tentative by construction.  Replay order is the deterministic
    order_key, never arrival order or wall-clock.
    """

    def __init__(self):
        self._ops: dict[str, Op] = {}
        self._watermark: tuple | None = None

    def apply(self, op: Op) -> bool:
        """Idempotent: re-delivery of the same op is a no-op, and a
        conflicting payload under a known op id is refused."""
        if (
            isinstance(op.lamport, bool)
            or not isinstance(op.lamport, int)
            or op.lamport < 0
        ):
            raise DeterminismError(f"bad lamport clock {op.lamport!r}")
        existing = self._ops.get(op.op_id)
        if existing is not None:
            if existing != op:
                raise DeterminismError(
                    f"op id {op.op_id!r} re-delivered with a "
                    "different payload; ids must be content-stable"
                )
            return False
        self._ops[op.op_id] = op
        return True

    def advance_watermark(self, op_id: str) -> None:
        op = self._ops.get(op_id)
        if op is None:
            raise DeterminismError(
                f"cannot commit unknown op {op_id!r}; the watermark "
                "may only cover persisted ops"
            )
        key = op.order_key()
        if self._watermark is not None and key < self._watermark:
            raise DeterminismError(
                "commit watermark must not regress; committed state "
                "would become tentative again"
            )
        self._watermark = key

    def _view(self, *, committed_only: bool) -> dict[str, str]:
        state: dict[str, str] = {}
        for op in sorted(self._ops.values(), key=Op.order_key):
            if committed_only and (
                self._watermark is None or op.order_key() > self._watermark
            ):
                continue
            state[op.key] = op.value
        return state

    def committed_view(self) -> dict[str, str]:
        return self._view(committed_only=True)

    def tentative_view(self) -> dict[str, str]:
        return self._view(committed_only=False)

    def tentative_op_ids(self) -> list[str]:
        return [
            op.op_id
            for op in sorted(self._ops.values(), key=Op.order_key)
            if self._watermark is None or op.order_key() > self._watermark
        ]


def _self_check() -> None:
    store = OfflineStore()
    a = Op("a1", "alice", 1, "title", "draft")
    b = Op("b1", "bob", 1, "title", "final")
    store.apply(b)
    store.apply(a)
    assert not store.apply(a)  # idempotent re-delivery
    # Deterministic order: alice before bob at equal lamport,
    # regardless of arrival order.
    assert store.tentative_view() == {"title": "final"}
    assert store.committed_view() == {}
    store.advance_watermark("a1")
    assert store.committed_view() == {"title": "draft"}
    assert store.tentative_op_ids() == ["b1"]
    assert lint_handler_source("let t = SystemTime::now();")
    assert lint_handler_source("state.merge(op.payload)") == []
    print("offline_merge_determinism self-check ok")


if __name__ == "__main__":
    _self_check()
