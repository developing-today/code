#!/usr/bin/env python3
"""Backup-watchdog escalation guard (#16304, lane OS slice).

Timer-ok/effect-failed divergence and day-old failed legs must escalate;
retired legs never count toward the verdict; verdict ok with a live
failed leg is a finding. Pure record validator.
"""

import sys


def validate(record):
    f = []
    if not isinstance(record, dict):
        return ["record-not-object"]
    legs = record.get("legs")
    if not isinstance(legs, list) or not legs:
        f.append("legs-missing")
        legs = []
    live_failed = False
    for leg in legs:
        if not isinstance(leg, dict):
            f.append("leg-not-object")
            continue
        name = leg.get("name") or "unnamed"
        if leg.get("retired") is True:
            if leg.get("counted_in_verdict") is True:
                f.append(f"retired-leg-counted-{name}")
            continue
        if leg.get("effect_ok") is not True:
            live_failed = True
            if leg.get("timer_ok") is True and leg.get("escalated") is not True:
                f.append(f"timer-effect-divergence-unescalated-{name}")
            age = leg.get("failed_since_hours")
            if (
                isinstance(age, (int, float))
                and age > 24
                and leg.get("escalated") is not True
            ):
                f.append(f"stale-failure-unescalated-{name}")
    if record.get("verdict") not in ("ok", "failed"):
        f.append("verdict-unnamed")
    elif record.get("verdict") == "ok" and live_failed:
        f.append("verdict-ok-with-failed-leg")
    return f


GOOD = {
    "verdict": "failed",
    "legs": [
        {
            "name": "state-backup",
            "timer_ok": True,
            "effect_ok": False,
            "retired": False,
            "failed_since_hours": 30,
            "escalated": True,
            "counted_in_verdict": True,
        },
        {
            "name": "home-backup",
            "timer_ok": False,
            "effect_ok": False,
            "retired": True,
            "failed_since_hours": 900,
            "escalated": False,
            "counted_in_verdict": False,
        },
        {
            "name": "home-mirror",
            "timer_ok": True,
            "effect_ok": True,
            "retired": False,
            "failed_since_hours": 0,
            "escalated": False,
            "counted_in_verdict": True,
        },
    ],
}


def main():
    findings = validate(GOOD)
    if findings:
        print("FAIL", findings)
        return 1
    print("backup_watchdog_escalation_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
