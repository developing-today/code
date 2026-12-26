#!/usr/bin/env python3
"""Keyring unlock audit guard (#10724).

Unlocking the laptop keyring after a daemon restart must leave an
audit trail: every unlock attempt is recorded in sequence, repeated
failures alert, consumers are notified on lock/unlock transitions
(so blocked Secret Service users retry instead of hanging), and no
plaintext secret ever lands in the audit record. Pure core; the
live keyring stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

MAX_UNALERTED_FAILURES = 3


@dataclass(frozen=True)
class Audit:
    keyring: str
    attempts_recorded: int = 1
    attempts_total: int = 1
    sequence_gapless: bool = True
    consecutive_failures: int = 0
    failure_alerted: bool = False
    consumers_notified: bool = True
    plaintext_in_record: bool = False


def validate(items) -> list:
    f = []
    for a in items:
        p = f"{a.keyring}:"
        if a.attempts_recorded < a.attempts_total:
            f.append(
                f"{p} unlock attempts unrecorded "
                f"({a.attempts_recorded}/{a.attempts_total})"
            )
        if not a.sequence_gapless:
            f.append(f"{p} audit sequence has gaps")
        if a.consecutive_failures >= MAX_UNALERTED_FAILURES and not a.failure_alerted:
            f.append(
                f"{p} {a.consecutive_failures} consecutive unlock failures must alert"
            )
        if not a.consumers_notified:
            f.append(f"{p} consumers must be notified on lock/unlock transition")
        if a.plaintext_in_record:
            f.append(f"{p} plaintext secret in audit record")
        if (
            a.attempts_recorded < 0
            or a.attempts_total < 0
            or a.consecutive_failures < 0
        ):
            f.append(f"{p} counts cannot be negative")
    return f


def _sound():
    return Audit("login", 2, 2, True, 0, False, True, False)


def _self_check():
    assert validate([_sound()]) == []
    assert validate([Audit("login", 0, 3, False, 5, False, False, True)])
    print("keyring_unlock_audit_guard self-check OK")


if __name__ == "__main__":
    _self_check()
