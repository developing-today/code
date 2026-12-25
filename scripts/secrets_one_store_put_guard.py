#!/usr/bin/env python3
"""secrets_one_store_put_guard (#18693). one-store-node secrets put through laptop dual-store writer. Pure decision core; live wiring stays with umbrella."""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class SecretsOneStorePutGuardSlice:
    name: str
    one_store_node_ok: bool = False
    authenticated_policy_gated: bool = False
    value_never_argv_logs: bool = False
    bitwarden_first: bool = False
    mirror_failure_named: bool = False
    unauth_refused_first: bool = False
    no_put_exposure: bool = False
    both_stores_stamped: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for t in items:
        if t.name in seen:
            f.append(f"{t.name}: duplicate slice name")
        seen.add(t.name)
        if not t.name.strip():
            f.append("slice name required")
        if not t.one_store_node_ok:
            f.append(
                f"{t.name}: Bitwarden-only node can put without a local mirror store configured"
            )
        if not t.authenticated_policy_gated:
            f.append(
                f"{t.name}: put travels an authenticated, policy-gated laptop broker route"
            )
        if not t.value_never_argv_logs:
            f.append(
                f"{t.name}: secret value travels on stdin or authenticated request body, never argv or logs"
            )
        if not t.bitwarden_first:
            f.append(
                f"{t.name}: laptop broker commits to Bitwarden first, then writes the 1Password mirror"
            )
        if not t.mirror_failure_named:
            f.append(
                f"{t.name}: mirror failure reports committed propagation pending with a name-only reconcile record"
            )
        if not t.unauth_refused_first:
            f.append(
                f"{t.name}: unauthenticated callers refused before either store is touched"
            )
        if not t.no_put_exposure:
            f.append(
                f"{t.name}: put operation not exposed beyond the gated broker route"
            )
        if not t.both_stores_stamped:
            f.append(f"{t.name}: both stores stamped after a successful dual-store put")
    return f


def _sound():
    return SecretsOneStorePutGuardSlice(
        "s1", True, True, True, True, True, True, True, True
    )


def _self_check():
    assert validate([_sound()]) == []
    assert validate([SecretsOneStorePutGuardSlice("s2")])
    print("secrets_one_store_put_guard self-check OK")


if __name__ == "__main__":
    _self_check()
