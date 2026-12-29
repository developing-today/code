#!/usr/bin/env python3
"""Reserve alert-escalation guard (#8925).

The alternate final reserve burned +16pp in ~1h unattributed; the
attribution, burn, and burn-rate slices cover measurement. This
core names the alerting contract: crossing the burn threshold
fires an alert inside a bound, an unacknowledged alert escalates,
the protected reserve route is not consumed before the alert, and
a silent window is never reported as healthy. Live wiring stays
with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

MAX_ALERT_DELAY_MINUTES = 15
MAX_ESCALATION_MINUTES = 60


@dataclass(frozen=True)
class ReserveAlert:
    reserve: str
    threshold_crossed: bool = True
    alert_delay_minutes: float = 5.0
    acknowledged: bool = True
    escalated: bool = False
    escalation_delay_minutes: float = 30.0
    reserve_consumed_before_alert: bool = False
    reported_healthy: bool = False


def validate(items) -> list:
    f = []
    for r in items:
        p = f"{r.reserve}:"
        if r.alert_delay_minutes < 0 or r.escalation_delay_minutes < 0:
            f.append(f"{p} alert delays cannot be negative")
        if r.threshold_crossed and r.alert_delay_minutes > MAX_ALERT_DELAY_MINUTES:
            f.append(
                f"{p} alert fired {r.alert_delay_minutes}m after threshold, over {MAX_ALERT_DELAY_MINUTES}m bound"
            )
        if r.threshold_crossed and not r.acknowledged and not r.escalated:
            f.append(f"{p} threshold alert neither acknowledged nor escalated")
        if r.escalated and r.escalation_delay_minutes > MAX_ESCALATION_MINUTES:
            f.append(
                f"{p} escalation took {r.escalation_delay_minutes}m, over {MAX_ESCALATION_MINUTES}m bound"
            )
        if r.reserve_consumed_before_alert:
            f.append(f"{p} protected reserve was consumed before its alert fired")
        if r.threshold_crossed and r.reported_healthy:
            f.append(
                f"{p} window reported healthy while the burn threshold was crossed"
            )
    return f


def _self_check():
    assert validate([ReserveAlert("final-reserve")]) == []
    assert validate(
        [
            ReserveAlert(
                "final-reserve",
                alert_delay_minutes=90,
                acknowledged=False,
                reserve_consumed_before_alert=True,
            )
        ]
    )
    print("reserve_alert_escalation_guard self-check OK")


if __name__ == "__main__":
    _self_check()
