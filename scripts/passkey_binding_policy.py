#!/usr/bin/env python3
"""Passkey (WebAuthn) binding policy core (#13973).

Passkeys are bound to the originating sign-in path by default:
a passkey registered while signing in via one provider path
authenticates only on that path unless the account explicitly
opts into standalone use.  Passkeys are unlimited per account
and may attach across providers, but every attach is audited,
a credential id may bind to exactly one account, and revoking
the originating path suspends path-bound passkeys (standalone
ones survive).  Pure decision core; WebAuthn ceremony wiring
stays with the umbrella.
"""

from __future__ import annotations

from dataclasses import dataclass, field


@dataclass
class Passkey:
    credential_id: str
    account: str
    origin_path: str  # provider path that registered it
    standalone: bool = False  # explicit opt-in
    revoked: bool = False


@dataclass
class Registry:
    keys: dict = field(default_factory=dict)  # credential_id -> Passkey
    audit: list = field(default_factory=list)
    revoked_paths: set = field(default_factory=set)  # (account, path)


def register(reg: Registry, key: Passkey, *, now: int) -> Passkey:
    if not key.credential_id.strip() or not key.origin_path.strip():
        raise ValueError("credential id and origin path required")
    existing = reg.keys.get(key.credential_id)
    if existing is not None and existing.account != key.account:
        raise ValueError("credential already bound to another account")
    if existing is not None and not existing.revoked:
        raise ValueError("credential already registered")
    reg.keys[key.credential_id] = key
    reg.audit.append(
        {
            "at": now,
            "change": "register",
            "credential": key.credential_id,
            "account": key.account,
            "path": key.origin_path,
            "standalone": key.standalone,
        }
    )
    return key


def may_authenticate(
    reg: Registry, credential_id: str, *, account: str, path: str
) -> tuple:
    key = reg.keys.get(credential_id)
    if key is None:
        return False, "unknown credential"
    if key.revoked:
        return False, "credential revoked"
    if key.account != account:
        return False, "credential bound to another account"
    if key.standalone:
        return True, "standalone passkey"
    if (account, key.origin_path) in reg.revoked_paths:
        return False, "originating path revoked; path-bound key suspended"
    if path != key.origin_path:
        return False, "path-bound passkey authenticates only on its origin path"
    return True, "origin path match"


def set_standalone(
    reg: Registry, credential_id: str, *, account: str, standalone: bool, now: int
) -> Passkey:
    key = reg.keys.get(credential_id)
    if key is None or key.account != account or key.revoked:
        raise ValueError("no such live credential for account")
    key.standalone = standalone
    reg.audit.append(
        {
            "at": now,
            "change": "standalone" if standalone else "path-bound",
            "credential": credential_id,
            "account": account,
        }
    )
    return key


def revoke_path(reg: Registry, *, account: str, path: str, now: int) -> None:
    reg.revoked_paths.add((account, path))
    reg.audit.append(
        {"at": now, "change": "revoke-path", "account": account, "path": path}
    )


def _self_check() -> None:
    reg = Registry()
    register(reg, Passkey("c1", "acct", "github"), now=1)
    register(reg, Passkey("c2", "acct", "google", standalone=True), now=2)
    assert may_authenticate(reg, "c1", account="acct", path="github")[0]
    assert not may_authenticate(reg, "c1", account="acct", path="google")[0]
    assert may_authenticate(reg, "c2", account="acct", path="github")[0]
    revoke_path(reg, account="acct", path="github", now=3)
    assert not may_authenticate(reg, "c1", account="acct", path="github")[0]
    assert may_authenticate(reg, "c2", account="acct", path="github")[0]
    print("passkey_binding_policy self-check ok")


if __name__ == "__main__":
    _self_check()
