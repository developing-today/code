#!/usr/bin/env python3
"""HTTP Max-Forwards proxy hop model (RFC 9110 §7.6.2) — issue #25663.

Max-Forwards limits proxy/gateway hops only for TRACE and OPTIONS.
A proxy receiving 0 must not forward: it answers as the final recipient.
A positive value is decremented before forwarding. On every other
method the field is ignored (never decremented, never terminating),
so a stray `Max-Forwards: 0` on GET/POST cannot black-hole traffic.
"""
from __future__ import annotations

from dataclasses import dataclass

SCOPED_METHODS = frozenset({"TRACE", "OPTIONS"})


@dataclass(frozen=True)
class HopDecision:
    action: str            # "forward" | "terminate" | "reject"
    forwarded_value: int | None  # Max-Forwards to send onward, if any
    reason: str


def parse_max_forwards(values: list[str]) -> int:
    """Parse the field value(s). Duplicates must agree; junk rejects."""
    if not values:
        raise ValueError("no Max-Forwards value")
    parsed = set()
    for raw in values:
        text = raw.strip()
        if not text.isdigit():
            raise ValueError(f"invalid Max-Forwards value {raw!r}")
        parsed.add(int(text))
    if len(parsed) > 1:
        raise ValueError(f"conflicting Max-Forwards values {sorted(parsed)}")
    return parsed.pop()


def proxy_hop(method: str, values: list[str] | None) -> HopDecision:
    """Decide one proxy hop for a request carrying Max-Forwards."""
    method = method.upper()
    if values is None:
        return HopDecision("forward", None, "no Max-Forwards field")
    if method not in SCOPED_METHODS:
        # Ignored entirely: do not even parse, so junk on GET cannot 400.
        return HopDecision("forward", None,
                           f"Max-Forwards ignored on {method}")
    try:
        value = parse_max_forwards(values)
    except ValueError as exc:
        return HopDecision("reject", None, str(exc))
    if value == 0:
        return HopDecision("terminate", None,
                           "Max-Forwards 0: answer as final recipient")
    return HopDecision("forward", value - 1,
                       f"decrement {value} -> {value - 1}")


def simulate_chain(method: str, initial: int | None, proxies: int) -> list[HopDecision]:
    """Walk a chain of proxies; stops at the first terminate/reject."""
    decisions: list[HopDecision] = []
    current = None if initial is None else [str(initial)]
    for _ in range(proxies):
        decision = proxy_hop(method, current)
        decisions.append(decision)
        if decision.action != "forward":
            break
        current = (None if decision.forwarded_value is None
                   else [str(decision.forwarded_value)])
    return decisions


def main() -> int:
    assert proxy_hop("TRACE", ["0"]).action == "terminate"
    assert proxy_hop("OPTIONS", ["1"]).forwarded_value == 0
    assert proxy_hop("GET", ["0"]).action == "forward"
    assert proxy_hop("POST", ["junk"]).action == "forward"
    chain = simulate_chain("TRACE", 2, proxies=5)
    assert [d.action for d in chain] == ["forward", "forward", "terminate"]
    print("http_max_forwards ok: TRACE/OPTIONS scoped, others ignored")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
