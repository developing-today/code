#!/usr/bin/env python3
"""HTTP 416 Range Not Satisfiable guard (#25855).

RFC 9110 section 15.5.17: a 416 response SHOULD carry
`Content-Range: bytes */<complete-length>` so the client can
resynchronize instead of guessing the current length. A range
whose first-byte-pos is at or beyond the complete length, a
zero suffix-length, or a last-byte-pos before first-byte-pos is
unsatisfiable/invalid; abusive overlapping-range bursts must be
bounded. Pure core; live download/upload handlers stay with the
umbrella.
"""
from __future__ import annotations
import re
from dataclasses import dataclass

MAX_RANGES = 16
MAX_OVERLAP_PAIRS = 4
_CONTENT_RANGE_416 = re.compile(r"^bytes \*/(\d+)$")


@dataclass(frozen=True)
class RangeSpec:
    first: int | None = None   # None = suffix range
    last: int | None = None    # None = open-ended (or suffix length
    suffix: int | None = None  #   when first is None)


@dataclass(frozen=True)
class RangeResponse:
    handler: str
    status: int = 416
    complete_length: int = 1000
    content_range: str | None = "bytes */1000"
    ranges: tuple = ()          # RangeSpec items from the request
    served: bool = False        # handler served bytes anyway


def _unsatisfiable(r: RangeSpec, complete: int) -> bool:
    if r.suffix is not None:
        return r.suffix <= 0 or complete == 0
    if r.first is None or r.first < 0:
        return True
    if r.last is not None and r.last < r.first:
        return True
    return r.first >= complete


def _span(r: RangeSpec, complete: int):
    if r.suffix is not None:
        return (max(0, complete - r.suffix), complete - 1)
    last = complete - 1 if r.last is None else min(r.last, complete - 1)
    return (r.first, last)


def validate(items) -> list:
    f = []
    for it in items:
        p = f"{it.handler}:"
        if it.complete_length < 0:
            f.append(f"{p} complete length cannot be negative")
            continue
        if len(it.ranges) > MAX_RANGES:
            f.append(f"{p} {len(it.ranges)} ranges exceeds burst bound "
                     f"{MAX_RANGES}")
        satisfiable = [r for r in it.ranges
                       if not _unsatisfiable(r, it.complete_length)]
        spans = [_span(r, it.complete_length) for r in satisfiable]
        overlaps = sum(1 for i in range(len(spans))
                       for j in range(i + 1, len(spans))
                       if spans[i][0] <= spans[j][1]
                       and spans[j][0] <= spans[i][1])
        if overlaps > MAX_OVERLAP_PAIRS:
            f.append(f"{p} {overlaps} overlapping range pairs exceeds "
                     f"bound {MAX_OVERLAP_PAIRS}")
        if it.ranges and not satisfiable and it.status != 416:
            f.append(f"{p} all ranges unsatisfiable but status is "
                     f"{it.status}, not 416")
        if it.status == 416:
            if satisfiable:
                f.append(f"{p} 416 returned although a range is "
                         f"satisfiable")
            if it.served:
                f.append(f"{p} bytes served on a 416 response")
            if it.content_range is None:
                f.append(f"{p} 416 without Content-Range "
                         f"bytes */<complete-length>")
            else:
                m = _CONTENT_RANGE_416.match(it.content_range.strip())
                if not m:
                    f.append(f"{p} 416 Content-Range "
                             f"{it.content_range!r} is not "
                             f"bytes */<complete-length>")
                elif int(m.group(1)) != it.complete_length:
                    f.append(f"{p} 416 Content-Range complete-length "
                             f"{m.group(1)} != actual "
                             f"{it.complete_length}")
    return f


def _sound():
    return RangeResponse("download", ranges=(RangeSpec(first=2000),))


def _self_check():
    assert validate([_sound()]) == []
    assert validate([RangeResponse("download", content_range=None,
                                   ranges=(RangeSpec(first=2000),))])
    assert validate([RangeResponse(
        "download", content_range="bytes */999",
        ranges=(RangeSpec(first=2000),))])
    assert validate([RangeResponse("download", status=206,
                                   ranges=(RangeSpec(first=2000),))])
    print("http_416_range_guard self-check OK")


if __name__ == "__main__":
    _self_check()
