#!/usr/bin/env python3
"""Seat-recycle guard: timers lost and /tmp staging fill
(code#27581, mirror of hatch-personal#483).

Pure policy core: after a sandbox recycle, expected timers must be
re-enabled (retired ones must stay off), and lane staging on tmpfs
must be bounded so autocommit `git add` cannot die on a full /tmp.
"""
from __future__ import annotations

from dataclasses import dataclass

TMP_WARN_FRACTION = 0.80
TMP_REFUSE_FRACTION = 0.95


@dataclass(frozen=True)
class TimerState:
    name: str
    expected: str        # enabled | retired
    enabled: bool
    active: bool


def timer_findings(timers: list[TimerState]) -> list[str]:
    out = []
    for t in timers:
        if t.expected == "enabled" and not (t.enabled and t.active):
            out.append(f"{t.name}: expected enabled+active after "
                       f"recycle, enabled={t.enabled} "
                       f"active={t.active}; re-enable")
        if t.expected == "retired" and (t.enabled or t.active):
            out.append(f"{t.name}: retired timer resurrected by "
                       f"recycle restore; disable again")
        if t.expected not in ("enabled", "retired"):
            out.append(f"{t.name}: unknown expectation "
                       f"{t.expected!r}; fail closed")
    return out


def tmp_decision(used_fraction: float,
                 staging_bytes: int,
                 tmp_bytes: int) -> tuple[str, str]:
    """Gate for starting lane staging / autocommit on tmpfs."""
    if tmp_bytes <= 0 or staging_bytes < 0:
        return ("refuse", "unmeasurable tmpfs; fail closed")
    if not 0.0 <= used_fraction <= 1.0:
        return ("refuse", "used_fraction out of range; fail closed")
    projected = used_fraction + staging_bytes / tmp_bytes
    if projected >= TMP_REFUSE_FRACTION:
        return ("refuse", f"staging would take /tmp to "
                          f"{projected:.0%}; prune lane staging "
                          f"first, autocommit git add would fail")
    if projected >= TMP_WARN_FRACTION:
        return ("warn", f"/tmp projected {projected:.0%}; prune "
                        f"stale lane staging soon")
    return ("ok", f"/tmp projected {projected:.0%}")


def prune_plan(staging: list[tuple[str, int, bool]]) -> list[str]:
    """(path, age_hours, has_unlanded_work) -> paths safe to prune.
    Never prune staging holding unlanded work, however old."""
    return [p for p, age, unlanded in staging
            if age >= 24 and not unlanded]


def _self_check() -> None:
    lost = TimerState("autocommit.timer", "enabled", False, False)
    assert timer_findings([lost])
    assert tmp_decision(0.97, 0, 100)[0] == "refuse"
    assert prune_plan([("/tmp/lane-a", 48, True)]) == []
    print("seat_recycle_guard self-check ok")


if __name__ == "__main__":
    _self_check()
