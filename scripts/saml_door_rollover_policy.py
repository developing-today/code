#!/usr/bin/env python3
"""SAML doors + key rollover policy core (#13796, story #13658).

Pure policy for slice S4: the SAML SSO endpoint authenticates
through the federation doors (GitHub/Google/Microsoft) as well as
the local door; the user lands on the same account row, NameID
stays the account_id regardless of door, and the assertion's
AuthnContext reflects the door class used. The SAML signing key
is a served set (OIDC Slice 5 pattern): overlapping metadata
publication of both certificates, active-key flip, retirement by
configuration — no SP flag day.
"""

from __future__ import annotations

DOORS = {
    "local": "password",
    "github": "federated",
    "google": "federated",
    "microsoft": "federated",
}
ROLLOVER_PHASES = ("publish-overlap", "flip-active", "retire-old")


class SamlError(ValueError):
    pass


def assertion(account_id, door):
    """NameID is the account_id for every door; only AuthnContext
    (and the audit trail) records which door authenticated."""
    if not account_id:
        raise SamlError("account_id required")
    if door not in DOORS:
        raise SamlError(f"unknown door {door!r}")
    return {
        "name_id": account_id,
        "authn_context": DOORS[door],
        "audit": {"door": door, "account": account_id},
    }


def metadata_set(keys):
    """Served signing set: exactly one active key; retiring keys
    stay published until their retirement phase completes."""
    keys = list(keys or [])
    if not keys:
        raise SamlError("no signing keys served")
    active = [k for k in keys if k.get("state") == "active"]
    if len(active) != 1:
        raise SamlError(f"exactly one active key required, got {len(active)}")
    for k in keys:
        if k.get("state") not in ("active", "published", "retired"):
            raise SamlError(f"unknown key state {k.get('state')!r}")
        if not k.get("cert"):
            raise SamlError("every served key publishes its certificate")
    served = [k["id"] for k in keys if k["state"] != "retired"]
    return {"active": active[0]["id"], "served": served}


def rollover_step(phase, keys, sp_acknowledged=False):
    """Phases run in order. Flipping active before the overlap is
    published, or retiring before SPs acknowledge the new set, is
    refused — that is the flag day this slice removes."""
    if phase not in ROLLOVER_PHASES:
        raise SamlError(f"unknown phase {phase!r}")
    states = {k["id"]: k["state"] for k in keys or []}
    if phase == "publish-overlap":
        if "published" not in states.values():
            raise SamlError("overlap needs a published next key")
    elif phase == "flip-active":
        if "published" not in states.values():
            raise SamlError("cannot flip before overlap publication")
    elif phase == "retire-old":
        if not sp_acknowledged:
            raise SamlError(
                "retirement needs SP acknowledgement of the new metadata set"
            )
    return {"phase": phase, "allowed": True}


def _self_check():
    a = assertion("acct-1", "github")
    assert a["name_id"] == "acct-1" and a["authn_context"] == "federated"
    keys = [
        {"id": "k1", "state": "active", "cert": "c1"},
        {"id": "k2", "state": "published", "cert": "c2"},
    ]
    assert metadata_set(keys)["served"] == ["k1", "k2"]
    assert rollover_step("flip-active", keys)["allowed"]
    print("saml_door_rollover_policy self-check ok")


if __name__ == "__main__":
    _self_check()
