#!/usr/bin/env python3
"""Stream metadata bound guard (code#28171).

Large graph reads must page metadata by cursor and bridge to verified
hosted uploads: single-upload, pending-data, and expected-hash part
limits are hard bounds, never silently exceeded. Pure policy core.
"""

from __future__ import annotations
from dataclasses import dataclass

SINGLE_UPLOAD_MAX = 2 * 1024**3
PENDING_MAX = 4 * 1024**3
HASH_PARTS_MAX = 64
PAGE_MAX = 1000


@dataclass(frozen=True)
class Plan:
    total_bytes: int
    part_bytes: int
    pending_bytes: int
    metadata_rows: int
    page_size: int
    hosted_verified: bool


def evaluate(p: Plan) -> list[str]:
    f = []
    if p.total_bytes <= 0 or p.part_bytes <= 0:
        f.append("nonpositive-size")
    if p.part_bytes > SINGLE_UPLOAD_MAX:
        f.append("part-exceeds-single-upload-limit")
    if p.pending_bytes > PENDING_MAX:
        f.append("pending-exceeds-limit")
    parts = -(-p.total_bytes // p.part_bytes) if p.part_bytes > 0 else 0
    if parts > HASH_PARTS_MAX and not p.hosted_verified:
        f.append("hash-parts-exceed-without-hosted-verification")
    if p.page_size <= 0 or p.page_size > PAGE_MAX:
        f.append("metadata-page-unbounded")
    if p.metadata_rows > p.page_size and p.page_size <= 0:
        f.append("metadata-whole-result-fetch")
    if p.total_bytes > SINGLE_UPLOAD_MAX and not p.hosted_verified:
        f.append("large-graph-not-bridged-to-hosted")
    return f


def _self_check() -> None:
    ok = Plan(10_560 * 1024**2, 8 * 1024**2, 1024**3, 42240, 500, True)
    assert evaluate(ok) == []
    assert evaluate(Plan(10**10, 8 * 1024**2, 0, 10, 500, False))
    print("stream_metadata_bound_guard self-check ok")


if __name__ == "__main__":
    _self_check()
