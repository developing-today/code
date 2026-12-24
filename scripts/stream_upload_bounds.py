#!/usr/bin/env python3
"""Bounded stream-upload admission core (#28171 slice).

The hosted HTTP path caps a single upload at 2 GiB, pending data at
4 GiB and expected-hash verification at 64 parts; the direct helper
must not accumulate whole-file metadata or fetch every chunk row in
one result. This core decides admission, cursor paging, concurrent
verification and reservation release with bounds that are independent
of total stream size. Host wiring (HTTP/R2/quota) stays on #28171.
"""
from __future__ import annotations
import math
from dataclasses import dataclass, field

GIB = 1024 ** 3
MAX_SINGLE_UPLOAD = 2 * GIB
MAX_PENDING = 4 * GIB
MAX_VERIFIED_PARTS = 64
MAX_PAGE_ROWS = 512
MAX_VERIFY_CONCURRENCY = 16


@dataclass(frozen=True)
class Decision:
    ok: bool
    reasons: tuple[str, ...] = ()
    parts: int = 0


def _positive_int(name: str, value: int) -> None:
    if not isinstance(value, int) or isinstance(value, bool) or value <= 0:
        raise ValueError(f"{name} must be a positive integer")


def admit_upload(total_bytes: int, part_bytes: int, pending_bytes: int,
                 *, verified: bool = True) -> Decision:
    """Admit only inside the hosted caps; never raise a cap implicitly."""
    _positive_int("total_bytes", total_bytes)
    _positive_int("part_bytes", part_bytes)
    if not isinstance(pending_bytes, int) or pending_bytes < 0:
        raise ValueError("pending_bytes must be a non-negative integer")
    parts = math.ceil(total_bytes / part_bytes)
    reasons = []
    if total_bytes > MAX_SINGLE_UPLOAD:
        reasons.append("single-upload cap exceeded: use multipart/direct path")
    if pending_bytes + total_bytes > MAX_PENDING:
        reasons.append("pending-data cap exceeded")
    if verified and parts > MAX_VERIFIED_PARTS:
        reasons.append(
            f"verified transfer needs {parts} parts > {MAX_VERIFIED_PARTS}; "
            "increase part size or use manifest-tree verification")
    return Decision(ok=not reasons, reasons=tuple(reasons), parts=parts)


def cursor_pages(total_parts: int, page_rows: int = MAX_PAGE_ROWS):
    """Yield (start, end) row windows; page size is hard-capped."""
    _positive_int("total_parts", total_parts)
    _positive_int("page_rows", page_rows)
    page = min(page_rows, MAX_PAGE_ROWS)
    start = 0
    while start < total_parts:
        end = min(start + page, total_parts)
        yield (start, end)
        start = end


def memory_bound_bytes(part_bytes: int, page_rows: int = MAX_PAGE_ROWS,
                       concurrency: int = 4) -> int:
    """Resident bound: one metadata page + in-flight part buffers only."""
    _positive_int("part_bytes", part_bytes)
    _positive_int("concurrency", concurrency)
    if concurrency > MAX_VERIFY_CONCURRENCY:
        raise ValueError("verification concurrency above bound")
    page = min(page_rows, MAX_PAGE_ROWS)
    return page * 128 + concurrency * part_bytes


@dataclass
class ReservationLedger:
    """Byte reservations: abort/complete always release, never leak."""
    capacity: int = MAX_PENDING
    _held: dict[str, int] = field(default_factory=dict)

    @property
    def held_bytes(self) -> int:
        return sum(self._held.values())

    def reserve(self, upload_id: str, nbytes: int) -> bool:
        _positive_int("nbytes", nbytes)
        if upload_id in self._held:
            return False  # duplicate reservation never double-counts
        if self.held_bytes + nbytes > self.capacity:
            return False
        self._held[upload_id] = nbytes
        return True

    def release(self, upload_id: str) -> int:
        return self._held.pop(upload_id, 0)


def missing_parts(expected: int, present: set[int]) -> list[int]:
    """Missing-part rejection set; out-of-range indices are an error."""
    _positive_int("expected", expected)
    bad = sorted(p for p in present if p < 0 or p >= expected)
    if bad:
        raise ValueError(f"part indices out of range: {bad}")
    return [p for p in range(expected) if p not in present]


if __name__ == "__main__":
    d = admit_upload(512 * 1024 ** 2, 8 * 1024 ** 2, 0)
    assert d.ok and d.parts == 64
    assert not admit_upload(10_560 * 1024 ** 2, 256 * 1024, 0).ok
    print("stream_upload_bounds self-check ok")
