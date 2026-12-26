#!/usr/bin/env python3
"""Keyring unlock-state guard (#10724).

After a daemon restart the laptop keyring stayed locked and Secret
Service consumers (agy) were blocked until a manual unlock. The
locked state must be detected, blocked consumers named, the manual
unlock path stated, and auto-unlock must never use stored
plaintext. Live wiring stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

MAX_LOCKED_HOURS_WITHOUT_ALERT = 1.0


@dataclass(frozen=True)
class KeyringState:
    host: str
    locked: bool = False
    locked_hours: float = 0.0
    blocked_consumers: tuple = ()
    alerted: bool = False
    manual_unlock_path: str = "interactive login unlock"
    auto_unlock_plaintext: bool = False
    recovery_probe_passed: bool = True
    reported_healthy: bool = True


def validate(items) -> list:
    f = []
    seen = set()
    for r in items:
        p = f"{r.host}:"
        if r.host in seen:
            f.append(f"{p} duplicate keyring state record")
        seen.add(r.host)
        if r.locked_hours < 0:
            f.append(f"{p} locked duration cannot be negative")
        if r.locked and not r.blocked_consumers:
            f.append(f"{p} keyring locked but no blocked consumers named")
        if (
            r.locked
            and r.locked_hours > MAX_LOCKED_HOURS_WITHOUT_ALERT
            and not r.alerted
        ):
            f.append(
                f"{p} keyring locked {r.locked_hours}h over {MAX_LOCKED_HOURS_WITHOUT_ALERT}h bound without alert"
            )
        if r.locked and not r.manual_unlock_path:
            f.append(f"{p} keyring locked with no manual unlock path named")
        if r.auto_unlock_plaintext:
            f.append(f"{p} auto-unlock uses stored plaintext")
        if not r.locked and not r.recovery_probe_passed:
            f.append(f"{p} keyring reported unlocked without a passing consumer probe")
        if r.locked and r.reported_healthy:
            f.append(f"{p} reported healthy while keyring is locked")
    return f


def _self_check():
    assert validate([KeyringState("amd-6")]) == []
    assert validate(
        [
            KeyringState(
                "amd-6",
                locked=True,
                locked_hours=3.0,
                blocked_consumers=("agy",),
                reported_healthy=False,
            )
        ]
    )
    print("keyring_unlock_state_guard self-check OK")


if __name__ == "__main__":
    _self_check()
