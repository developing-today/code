"""HTTP 431 header-size alignment across proxy hops (#25937).

Per-hop header buffer budgets live in one place (a chain of
``HopBudget``).  Alignment rule: budgets are non-increasing from
edge to origin — an upstream hop must never accept headers a
downstream hop will reject, so the client gets one deterministic
431 at the first hop that cannot take the request.  The 431
response is non-cacheable (``Cache-Control: no-store``), names the
oversized header *field*, and never logs or echoes header *values*.
"""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class HopBudget:
    name: str
    max_total_bytes: int
    max_single_bytes: int

    def __post_init__(self):
        if self.max_total_bytes <= 0 or self.max_single_bytes <= 0:
            raise ValueError("header budgets must be positive")
        if self.max_single_bytes > self.max_total_bytes:
            raise ValueError("single-header budget exceeds total budget")


def validate_chain(chain: list[HopBudget]) -> list[str]:
    """Alignment violations: a hop accepting more than the next hop."""
    problems = []
    for upstream, downstream in zip(chain, chain[1:]):
        if upstream.max_total_bytes > downstream.max_total_bytes:
            problems.append(
                f"{upstream.name} total budget {upstream.max_total_bytes} "
                f"exceeds {downstream.name} {downstream.max_total_bytes}"
            )
        if upstream.max_single_bytes > downstream.max_single_bytes:
            problems.append(
                f"{upstream.name} single-header budget "
                f"{upstream.max_single_bytes} exceeds {downstream.name} "
                f"{downstream.max_single_bytes}"
            )
    return problems


def check_headers(headers: dict[str, str], budget: HopBudget) -> dict | None:
    """None if within budget, else a 431 response description.

    The oversized field is named; values are never included.
    """
    total = 0
    for field, value in headers.items():
        size = len(field.encode()) + len(value.encode()) + 4  # ": " + CRLF
        total += size
        if size > budget.max_single_bytes:
            return _response(budget, field)
    if total > budget.max_total_bytes:
        largest = max(headers, key=lambda f: len(headers[f].encode()), default="")
        return _response(budget, largest)
    return None


def _response(budget: HopBudget, field: str) -> dict:
    return {
        "status": 431,
        "reason": "Request Header Fields Too Large",
        "headers": {"Cache-Control": "no-store"},
        "oversized_field": field,
        "hop": budget.name,
        "body": f"header field {field!r} exceeds {budget.name} header budget",
    }
