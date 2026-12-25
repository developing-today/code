#!/usr/bin/env python3
"""Six-cliff load-test curve record guard (#18847).

The programme runs at least the hot-world fan-out and journal-replay
cliffs end to end on current main, reproducibly; each run's curve
and the cliff's measured location are recorded in the book's
measurement chapter; every remaining named cliff is measured the
same way or filed as its own follow-up linked here. Pure core.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class CliffRun:
    name: str
    fanout_run: bool = True
    replay_run: bool = True
    reproducible: bool = True
    commit_named: bool = True
    curve_recorded: bool = True
    cliff_location_recorded: bool = True
    book_chapter_recorded: bool = True
    remaining_filed: bool = True


def validate(items) -> list:
    f = []
    for it in items:
        p = f"{it.name}:"
        if not it.fanout_run:
            f.append(f"{p} hot-world fan-out cliff not run end to end")
        if not it.replay_run:
            f.append(f"{p} journal-replay cliff not run end to end")
        if not it.reproducible:
            f.append(f"{p} run not reproducible")
        if not it.commit_named:
            f.append(f"{p} run commit/host not named")
        if not it.curve_recorded:
            f.append(f"{p} curve not recorded")
        if not it.cliff_location_recorded:
            f.append(f"{p} cliff measured location not recorded")
        if not it.book_chapter_recorded:
            f.append(f"{p} not recorded in book measurement chapter")
        if not it.remaining_filed:
            f.append(f"{p} remaining cliffs neither measured nor filed")
    return f


def _self_check():
    assert validate([CliffRun("s")]) == []
    assert validate([CliffRun("s", fanout_run=False)])
    assert validate([CliffRun("s", curve_recorded=False)])
    assert validate([CliffRun("s", remaining_filed=False)])
    print("six_cliff_curve_record_guard self-check OK")


if __name__ == "__main__":
    _self_check()
