#!/usr/bin/env python3
"""pm-aggregator bounded-read core (#14060 slice).

Search measured 33.5 s / 941 KB and the registry twin shipped
6.7 MB / 28,479 records. This core bounds page size and payload,
requires an index/projection (never a per-query full scan), and
decides cold-cache behaviour so no request waits on a cold merge.
Targets: search <1 s, sessions first-hit <2 s. Server wiring and
live re-measurement stay on #14060.
"""
from __future__ import annotations
import math
from dataclasses import dataclass

MAX_PAGE = 100
MAX_PAYLOAD_BYTES = 256 * 1024
SEARCH_TARGET_S = 1.0
SESSIONS_TARGET_S = 2.0


@dataclass(frozen=True)
class Page:
    offset: int
    limit: int
    total: int
    pages: int


def paginate(total: int, page: int = 1, per_page: int = 50) -> Page:
    """Windowed read: per_page hard-capped, page clamped into range."""
    if total < 0:
        raise ValueError("total must be non-negative")
    limit = max(1, min(per_page, MAX_PAGE))
    pages = max(1, math.ceil(total / limit))
    page = max(1, min(page, pages))
    return Page(offset=(page - 1) * limit, limit=limit,
                total=total, pages=pages)


def payload_ok(nbytes: int) -> bool:
    return 0 <= nbytes <= MAX_PAYLOAD_BYTES


def search_plan(*, indexed: bool, per_page: int) -> tuple[bool, tuple[str, ...]]:
    reasons = []
    if not indexed:
        reasons.append("full in-memory scan per query refused: "
                       "use index or precomputed projection")
    if per_page > MAX_PAGE:
        reasons.append(f"per_page {per_page} exceeds cap {MAX_PAGE}")
    return (not reasons, tuple(reasons))


def cold_cache_action(*, cache_warm: bool, stale_available: bool) -> str:
    """No request waits on a cold merge: serve stale while the
    projection rebuilds, or a bounded empty page if nothing stale."""
    if cache_warm:
        return "serve"
    if stale_available:
        return "serve-stale-rebuild-async"
    return "serve-empty-rebuild-async"


def targets_met(search_s: float, sessions_first_hit_s: float,
                registry_bytes: int) -> tuple[bool, tuple[str, ...]]:
    reasons = []
    if search_s >= SEARCH_TARGET_S:
        reasons.append(f"search {search_s}s not < {SEARCH_TARGET_S}s")
    if sessions_first_hit_s >= SESSIONS_TARGET_S:
        reasons.append(
            f"sessions first-hit {sessions_first_hit_s}s not "
            f"< {SESSIONS_TARGET_S}s")
    if not payload_ok(registry_bytes):
        reasons.append(f"registry twin {registry_bytes} B exceeds "
                       f"{MAX_PAYLOAD_BYTES} B bound")
    return (not reasons, tuple(reasons))


if __name__ == "__main__":
    p = paginate(28_479, page=1, per_page=10_000)
    assert p.limit == MAX_PAGE and p.offset == 0
    assert not targets_met(33.5, 36.0, 6_700_000)[0]
    print("pm_aggregator_read_bounds self-check ok")
