#!/usr/bin/env python3
"""Sustained-reading confirmation for critical-power sleep (issue #1687).

UPower acts on a single sample; on 2026-10-28 a glitched reading put
amd-6 into hybrid-sleep for ~2h40m while the battery was in fact at
99% on AC.  This core decides, from a window of power-supply samples,
whether a critical-power sleep may proceed: only a sustained,
AC-offline, discharging run at/below the critical percentage, with no
implausible jump into critical and no rebound, confirms.  Anything
else holds (inhibit) -- a false sleep is worse than a delayed one,
and a genuine drain stays critical across the confirmation window.
"""

from __future__ import annotations
from dataclasses import dataclass

CRITICAL_PERCENT = 5
ACTION_PERCENT = 2
CONFIRM_SAMPLES = 3
CONFIRM_SPAN_S = 60
# A real battery cannot fall from above this to critical inside one
# confirmation window; such a step is a glitched sample, not a drain.
GLITCH_FROM_PERCENT = 20
REBOUND_TOLERANCE = 1


@dataclass(frozen=True)
class Reading:
    ts: float
    percent: float
    charging: bool
    ac_online: bool


def _valid(r):
    return 0 <= r.percent <= 100 and r.ts >= 0


def evaluate(samples):
    """Return {action: allow_sleep|hold|not_critical, reasons:[...]}."""
    reasons = []
    if not samples:
        return {"action": "hold", "reasons": ["no samples"]}
    if any(not _valid(r) for r in samples):
        return {"action": "hold", "reasons": ["invalid sample in window"]}
    if any(b.ts <= a.ts for a, b in zip(samples, samples[1:])):
        return {"action": "hold", "reasons": ["samples not strictly time-ordered"]}
    latest = samples[-1]
    if latest.ac_online or latest.charging:
        return {
            "action": "not_critical",
            "reasons": ["AC online or charging: critical sleep not applicable"],
        }
    if latest.percent > CRITICAL_PERCENT:
        return {
            "action": "not_critical",
            "reasons": [f"latest {latest.percent}% above critical {CRITICAL_PERCENT}%"],
        }
    # Implausible jump into critical within the window.
    for r in samples[:-1]:
        if r.percent > GLITCH_FROM_PERCENT and latest.ts - r.ts <= CONFIRM_SPAN_S:
            reasons.append(
                f"glitch-shaped jump {r.percent}% -> {latest.percent}% "
                f"within {latest.ts - r.ts:.0f}s"
            )
    tail = []
    for r in reversed(samples):
        if r.ac_online or r.charging or r.percent > CRITICAL_PERCENT:
            break
        tail.append(r)
    tail.reverse()
    if len(tail) < CONFIRM_SAMPLES:
        reasons.append(
            f"only {len(tail)} consecutive critical sample(s), need {CONFIRM_SAMPLES}"
        )
    elif tail[-1].ts - tail[0].ts < CONFIRM_SPAN_S:
        reasons.append(
            f"critical span {tail[-1].ts - tail[0].ts:.0f}s "
            f"< {CONFIRM_SPAN_S}s confirmation window"
        )
    if tail and max(r.percent for r in tail) - tail[0].percent > REBOUND_TOLERANCE:
        reasons.append("percent rebounded inside critical window")
    if reasons:
        return {"action": "hold", "reasons": reasons}
    return {
        "action": "allow_sleep",
        "reasons": [
            f"sustained critical: {len(tail)} samples over "
            f"{tail[-1].ts - tail[0].ts:.0f}s, AC offline, "
            f"latest {latest.percent}%"
        ],
    }


def self_check():
    ok = [
        Reading(0, 4, False, False),
        Reading(30, 3, False, False),
        Reading(75, 2, False, False),
    ]
    assert evaluate(ok)["action"] == "allow_sleep"
    glitch = [Reading(0, 99, False, False), Reading(15, 2, False, False)]
    assert evaluate(glitch)["action"] == "hold"
    assert evaluate([Reading(0, 99, True, True)])["action"] == "not_critical"
    print("power_guard_confirmation self-check ok")


if __name__ == "__main__":
    self_check()
