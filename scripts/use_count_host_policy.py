#!/usr/bin/env python3
"""IDEA-0291 (#22349): use-count bounds are host-local, never protocol state.

A bound carried in replicated/protocol state cannot converge across a
partition (each side decrements independently), so the protocol record
must not carry one. The hosting node enforces its own local counter;
divergent local counts across hosts are expected, not an error.
"""

from __future__ import annotations

PROTOCOL_FORBIDDEN_FIELDS = frozenset(
    {"use_count", "use_count_bound", "remaining_uses", "max_uses", "uses_left"}
)


def validate_protocol_record(record: dict) -> list[str]:
    """Protocol/replicated records must carry no use-count bound."""
    errors = []
    for field in sorted(PROTOCOL_FORBIDDEN_FIELDS & record.keys()):
        errors.append(
            f"protocol record carries {field!r}: use-count bounds are "
            "host-local (IDEA-0291), drop it from protocol state"
        )
    return errors


class HostUseCounter:
    """Local enforcement on one hosting node. Not replicated."""

    def __init__(self, bound: int):
        if not isinstance(bound, int) or isinstance(bound, bool) or bound < 0:
            raise ValueError("bound must be a non-negative int")
        self.bound = bound
        self.used = 0

    @property
    def remaining(self) -> int:
        return max(0, self.bound - self.used)

    def try_use(self) -> bool:
        if self.used >= self.bound:
            return False
        self.used += 1
        return True


def partition_verdict(hosts: list[HostUseCounter]) -> dict:
    """Divergent local counts after a partition are acceptable.

    The only invariant is per-host: no host exceeds its own bound.
    There is deliberately no global sum check -- that is the
    non-convergent protocol bound this policy removes.
    """
    violations = [i for i, h in enumerate(hosts) if h.used > h.bound]
    return {
        "ok": not violations,
        "violations": violations,
        "total_used": sum(h.used for h in hosts),
        "note": "total may exceed any single bound; enforcement is host-local",
    }


def _self_check() -> None:
    assert validate_protocol_record({"id": "x"}) == []
    assert validate_protocol_record({"id": "x", "max_uses": 3})
    a, b = HostUseCounter(2), HostUseCounter(2)
    assert [a.try_use(), a.try_use(), a.try_use()] == [True, True, False]
    assert b.try_use()
    assert partition_verdict([a, b])["ok"]


if __name__ == "__main__":
    _self_check()
    print("use_count_host_policy: ok")
