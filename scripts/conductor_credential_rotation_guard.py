#!/usr/bin/env python3
"""Conductor credential rotation guard (#16840).

An enrolled conductor identity must not silently expire mid-service:
rotation is warned inside a window before expiry, the new credential
overlaps the old long enough to prove itself, the old credential is
revoked after cutover, and identity continuity (same enrolled
identity, not a borrowed or fresh one) is preserved across rotation.
Pure core; live enrollment stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

WARN_WINDOW_DAYS = 14


@dataclass(frozen=True)
class Rotation:
    identity: str
    days_to_expiry: float = 30.0
    expiry_warned: bool = False
    rotated: bool = False
    overlap_proven: bool = False
    old_revoked: bool = False
    identity_preserved: bool = True
    borrowed_identity: bool = False


def validate(items) -> list:
    f = []
    for r in items:
        p = f"{r.identity}:"
        if r.days_to_expiry < 0 and not r.rotated:
            f.append(f"{p} credential expired without rotation")
        if (
            0 <= r.days_to_expiry <= WARN_WINDOW_DAYS
            and not r.expiry_warned
            and not r.rotated
        ):
            f.append(f"{p} expiry within {WARN_WINDOW_DAYS}d must be warned")
        if r.rotated and not r.overlap_proven:
            f.append(f"{p} rotation requires overlap proof of the new credential")
        if r.rotated and r.overlap_proven and not r.old_revoked:
            f.append(f"{p} old credential must be revoked after cutover")
        if r.rotated and not r.identity_preserved:
            f.append(f"{p} rotation must preserve the enrolled identity")
        if r.borrowed_identity:
            f.append(f"{p} conductor must not borrow another identity")
    return f


def _sound():
    return Rotation("fleet-conductor", 30.0, False, True, True, True, True, False)


def _self_check():
    assert validate([_sound()]) == []
    assert validate([Rotation("fleet-conductor", -1.0)])
    print("conductor_credential_rotation_guard self-check OK")


if __name__ == "__main__":
    _self_check()
