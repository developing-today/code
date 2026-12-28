#!/usr/bin/env python3
"""Attachment-dispatch live wiring / seccomp native Roc tier guard (#22855).

Bounded slice: pure validation core for the named invariants.
Live/host wiring stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class Record:
    name: str
    live_verb_wired: bool = True
    migration_applied: bool = True
    registry_persisted: bool = True
    seccomp_confined: bool = True
    no_new_privs: bool = True
    syscall_allowlist: bool = True
    dispatch_audited: bool = True
    fail_closed: bool = True
    unconfined_fallback: bool = False


def validate(items) -> list:
    f = []
    for it in items:
        p = f"{it.name}:"
        if not it.live_verb_wired:
            f.append(f"{p} attachment-dispatch live verb not wired")
        if not it.migration_applied:
            f.append(f"{p} attachment-dispatch migration not applied")
        if not it.registry_persisted:
            f.append(f"{p} dispatch registry not persisted")
        if not it.seccomp_confined:
            f.append(f"{p} native Roc tier not seccomp-confined")
        if not it.no_new_privs:
            f.append(f"{p} native tier runs without no_new_privs")
        if not it.syscall_allowlist:
            f.append(f"{p} native tier syscall set not allowlisted")
        if not it.dispatch_audited:
            f.append(f"{p} attachment dispatch not audited")
        if not it.fail_closed:
            f.append(f"{p} dispatch failure does not fail closed")
        if it.unconfined_fallback:
            f.append(f"{p} unconfined native fallback present")
    return f


def _self_check():
    assert validate([Record("a")]) == []
    assert validate([Record("a", live_verb_wired=False)])
    assert validate([Record("a", unconfined_fallback=True)])
    print("attachment_dispatch_seccomp_guard self-check OK")


if __name__ == "__main__":
    _self_check()
