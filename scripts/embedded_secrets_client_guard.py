#!/usr/bin/env python3
"""Embedded secrets client guard (#13950).

Embedding 1Password+Bitwarden in fleet binary: configurable
feature, static-musl compatible, size/attack-surface delta
measured, per-node-class opt-in, external-CLI fallback kept,
secrets by name only, rollback to pinned prior binary.
Pure decision core; live wiring stays with umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass

STORES = ("1password", "bitwarden")
GATING = ("compile-time", "runtime")


@dataclass(frozen=True)
class EmbeddedClient:
    store: str
    gating: str = ""
    musl_compatible: bool = False
    size_delta_measured: bool = False
    node_classes_declared: bool = False
    cli_fallback: bool = False
    secrets_by_name_only: bool = True
    rollback_pinned: bool = False
    default_on: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for c in items:
        if c.store not in STORES:
            f.append(f"{c.store}: unknown store")
        if c.store in seen:
            f.append(f"{c.store}: duplicate store client")
        seen.add(c.store)
        if c.gating not in GATING:
            f.append(
                f"{c.store}: feature gating must be decided (compile-time or runtime)"
            )
        if not c.musl_compatible:
            f.append(f"{c.store}: client must fit static-musl distribution")
        if not c.size_delta_measured:
            f.append(f"{c.store}: size/attack-surface delta must be measured")
        if not c.node_classes_declared:
            f.append(f"{c.store}: node classes carrying client must be declared")
        if not c.cli_fallback:
            f.append(f"{c.store}: external-CLI fallback required for field hot-fix")
        if not c.secrets_by_name_only:
            f.append(f"{c.store}: secrets referenced by name only, never values")
        if not c.rollback_pinned:
            f.append(f"{c.store}: rollback to pinned prior binary required")
        if c.default_on:
            f.append(f"{c.store}: embedded client must not default on before soak")
    return f


def _sound():
    return EmbeddedClient("bitwarden", "runtime", True, True, True, True, True, True)


def _self_check():
    assert validate([_sound()]) == []
    assert validate([EmbeddedClient("bitwarden")])
    print("embedded_secrets_client_guard self-check OK")


if __name__ == "__main__":
    _self_check()
