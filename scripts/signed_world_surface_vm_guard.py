#!/usr/bin/env python3
"""Signed world-surface VM coverage guard (#19744).

The five world-surface cases need real verified signed provenance
before normal consent/join, in Chromium and Firefox against both
file and iroh NixOS instances. No unsigned bypass, no admission
weakening, signed config never inside the Nix build sandbox, and
hosted coverage stays independent (not VM equivalence). Pure core;
live VM wiring stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

CASES = ("screen-grid", "keypress", "paste", "records-cursor", "resize")
BROWSERS = ("chromium", "firefox")
INSTANCES = ("file", "iroh")


@dataclass(frozen=True)
class Coverage:
    name: str
    cases: tuple = CASES
    browsers: tuple = BROWSERS
    instances: tuple = INSTANCES
    signed_provenance: bool = True
    disposable_fixture: bool = True
    test_only_path: bool = True
    verified_before_consent: bool = True
    accept_once_exact: bool = True
    records_socket_bound: bool = True
    unsigned_bypass: bool = False
    admission_weakened: bool = False
    in_nix_sandbox: bool = False
    hosted_independent: bool = True
    unrelated_fixture_replaced: bool = False


def validate(items) -> list:
    f = []
    for it in items:
        p = f"{it.name}:"
        for c in CASES:
            if c not in it.cases:
                f.append(f"{p} world-surface case {c} missing")
        for b in BROWSERS:
            if b not in it.browsers:
                f.append(f"{p} browser {b} missing from signed lane")
        for i in INSTANCES:
            if i not in it.instances:
                f.append(f"{p} instance {i} missing (file/iroh separate)")
        if not it.signed_provenance:
            f.append(f"{p} fixture provenance not signed")
        if not it.disposable_fixture:
            f.append(f"{p} signed fixture not disposable")
        if not it.test_only_path:
            f.append(f"{p} provenance not via supported test-only path")
        if not it.verified_before_consent:
            f.append(f"{p} provenance not verified before consent/join")
        if not it.accept_once_exact:
            f.append(f"{p} normal verification/accept-once not exact")
        if not it.records_socket_bound:
            f.append(f"{p} records socket release binding not preserved")
        if it.unsigned_bypass:
            f.append(f"{p} unsigned bypass added")
        if it.admission_weakened:
            f.append(f"{p} admission weakened")
        if it.in_nix_sandbox:
            f.append(f"{p} signed config enabled in Nix build sandbox")
        if not it.hosted_independent:
            f.append(f"{p} hosted coverage claimed as VM equivalence")
        if it.unrelated_fixture_replaced:
            f.append(f"{p} unrelated lobby fixture replaced")
    return f


def _self_check():
    assert validate([Coverage("a")]) == []
    assert validate([Coverage("a", unsigned_bypass=True)])
    assert validate([Coverage("a", browsers=("firefox",))])
    assert validate([Coverage("a", in_nix_sandbox=True)])
    print("signed_world_surface_vm_guard self-check OK")


if __name__ == "__main__":
    _self_check()
