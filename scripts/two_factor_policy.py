#!/usr/bin/env python3
"""Configurable two-factor policy core (#13974).

Users may enable two-factor as any combination they choose — SSO
plus passkey, two passkeys, two SSO providers — configured by
themselves.  Accounts default to single-factor until enabled.
The two factors must be distinct paths: the same provider
identity or passkey cannot satisfy both steps.  A sign-in that
has satisfied only the first factor holds a pending-authentication
state (no tokens) until the second distinct factor is satisfied.
Pure decision core; store/session wiring stays with the umbrella.
"""

from __future__ import annotations

from dataclasses import dataclass, field

FACTOR_KINDS = frozenset({"sso", "passkey"})


@dataclass(frozen=True)
class Factor:
    kind: str
    factor_id: str
    active: bool = True

    @property
    def path(self) -> tuple:
        return (self.kind, self.factor_id)


@dataclass
class Policy:
    enabled: bool = False
    required_paths: tuple = ()  # exactly two distinct paths when enabled
    audit: list = field(default_factory=list)


def configure(policy: Policy, held, required_paths, *, actor: str, now: int) -> Policy:
    """Self-configuration: required paths must be two distinct
    active paths the account actually holds.  Every change is
    audited and takes effect on the next sign-in."""
    held_active = {f.path for f in held if f.active and f.kind in FACTOR_KINDS}
    paths = [tuple(p) for p in required_paths]
    if len(paths) != 2:
        raise ValueError("two-factor requires exactly two factor paths")
    if paths[0] == paths[1]:
        raise ValueError("the two factors must be distinct paths")
    missing = [p for p in paths if p not in held_active]
    if missing:
        raise ValueError(f"required paths not held/active: {missing}")
    policy.enabled = True
    policy.required_paths = tuple(paths)
    policy.audit.append(
        {
            "at": now,
            "actor": actor,
            "change": "enable",
            "paths": [list(p) for p in paths],
        }
    )
    return policy


def disable(policy: Policy, *, actor: str, now: int) -> Policy:
    policy.enabled = False
    policy.required_paths = ()
    policy.audit.append({"at": now, "actor": actor, "change": "disable"})
    return policy


@dataclass
class SignIn:
    satisfied: list = field(default_factory=list)  # paths, in order

    def state(self, policy: Policy) -> str:
        if not policy.enabled:
            return "authenticated" if self.satisfied else "pending-first-factor"
        distinct = {tuple(p) for p in self.satisfied}
        if set(policy.required_paths) <= distinct:
            return "authenticated"
        if distinct & set(policy.required_paths):
            return "pending-second-factor"  # no tokens, no account access
        return "pending-first-factor"

    def satisfy(self, policy: Policy, factor: Factor) -> str:
        if not factor.active or factor.kind not in FACTOR_KINDS:
            raise ValueError("inactive or unknown factor cannot satisfy a step")
        if factor.path in [tuple(p) for p in self.satisfied]:
            raise ValueError("same path cannot satisfy both steps")
        self.satisfied.append(factor.path)
        return self.state(policy)


def tokens_may_issue(policy: Policy, signin: SignIn) -> bool:
    return signin.state(policy) == "authenticated"


def _self_check() -> None:
    held = [
        Factor("sso", "github"),
        Factor("passkey", "key-1"),
        Factor("passkey", "key-2"),
    ]
    policy = configure(
        Policy(),
        held,
        [("passkey", "key-1"), ("passkey", "key-2")],
        actor="account",
        now=1,
    )
    s = SignIn()
    assert s.satisfy(policy, held[1]) == "pending-second-factor"
    assert not tokens_may_issue(policy, s)
    assert s.satisfy(policy, held[2]) == "authenticated"
    print("two_factor_policy self-check ok")


if __name__ == "__main__":
    _self_check()
