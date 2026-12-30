#!/usr/bin/env python3
"""sso_first_consumer_loop_guard (#13416). SSO first-consumer slice: devtoday tokens accepted, owner/orchestrator/agent/read-only enforced server-side on writes, each door same account, pattern documented; linking dependency stays named. Pure decision core; live wiring stays with umbrella."""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class SsoFirstConsumerLoopGuardSlice:
    name: str
    token_accepted: bool = False
    roles_server_side: bool = False
    readonly_cannot_write: bool = False
    agent_role_scoped: bool = False
    each_door_same_account: bool = False
    pattern_documented: bool = False
    linking_dependency_named: bool = False
    expired_token_refused: bool = False


def validate(items) -> list:
    f = []
    seen = set()
    for t in items:
        if t.name in seen:
            f.append(f"{t.name}: duplicate slice name")
        seen.add(t.name)
        if not t.name.strip():
            f.append("slice name required")
        if not t.token_accepted:
            f.append(f"{t.name}: consumer must accept devtoday SSO tokens")
        if not t.roles_server_side:
            f.append(f"{t.name}: roles enforced server-side on writes, not client-only")
        if not t.readonly_cannot_write:
            f.append(f"{t.name}: read-only role must be refused writes")
        if not t.agent_role_scoped:
            f.append(f"{t.name}: agent role must be scoped, not owner-equivalent")
        if not t.each_door_same_account:
            f.append(f"{t.name}: each linked door must land on same account")
        if not t.pattern_documented:
            f.append(f"{t.name}: per-app integration pattern must be documented")
        if not t.linking_dependency_named:
            f.append(f"{t.name}: linking-issue dependency must stay named while open")
        if not t.expired_token_refused:
            f.append(f"{t.name}: expired/invalid token must be refused")
    return f


def _sound():
    return SsoFirstConsumerLoopGuardSlice(
        "s1", True, True, True, True, True, True, True, True
    )


def _self_check():
    assert validate([_sound()]) == []
    assert validate([SsoFirstConsumerLoopGuardSlice("s2")])
    print("sso_first_consumer_loop_guard self-check OK")


if __name__ == "__main__":
    _self_check()
