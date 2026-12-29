#!/usr/bin/env python3
"""One-time-token bootstrap policy core (#13952).

Pure core for the fleet-init redemption contract: a token is
single-use, short-lived, scope-bound, and redeemed exactly once;
replay, expiry, and scope widening are named refusals. The
generation command's name is deliberately unsettled in the issue
(decider: Drew) — this core chooses no name and mints no token.
"""

from __future__ import annotations

MAX_LIFETIME_SECONDS = 3600
SCOPES = ("broker_token", "store_access", "enrollment")
STATES = ("issued", "redeemed", "expired", "revoked")


class TokenError(ValueError):
    pass


def validate_issue(request, now):
    """An issuance request: known scopes only, bounded lifetime,
    bound to one intended node identity."""
    if not isinstance(request, dict):
        raise TokenError("request must be an object")
    scopes = request.get("scopes")
    if (
        not isinstance(scopes, list)
        or not scopes
        or any(s not in SCOPES for s in scopes)
        or len(set(scopes)) != len(scopes)
    ):
        raise TokenError("scopes must be a non-empty known set")
    lifetime = request.get("lifetime_seconds")
    if (
        not isinstance(lifetime, int)
        or isinstance(lifetime, bool)
        or not 1 <= lifetime <= MAX_LIFETIME_SECONDS
    ):
        raise TokenError("lifetime out of bound")
    node = request.get("node")
    if not isinstance(node, str) or not node.strip():
        raise TokenError("token must bind one node identity")
    if request.get("single_use") is not True:
        raise TokenError("bootstrap tokens are single-use only")
    return {
        "state": "issued",
        "scopes": sorted(scopes),
        "node": node,
        "issued_at": now,
        "expires_at": now + lifetime,
    }


def redeem(token, node, scopes, now):
    """Exactly-once redemption. Returns the granted record or a
    named refusal; a redeemed token can never redeem again, and
    asking for more than was issued refuses the whole redemption
    rather than granting a subset silently."""
    if token.get("state") != "issued":
        return {"granted": False, "reason": f"token already {token.get('state')}"}
    if now >= token["expires_at"]:
        return {"granted": False, "reason": "token expired", "state": "expired"}
    if node != token["node"]:
        return {"granted": False, "reason": "node mismatch"}
    extra = sorted(set(scopes) - set(token["scopes"]))
    if extra:
        return {"granted": False, "reason": f"scope widening refused: {extra}"}
    if not scopes:
        return {"granted": False, "reason": "no scopes requested"}
    return {
        "granted": True,
        "state": "redeemed",
        "scopes": sorted(scopes),
        "node": node,
        "redeemed_at": now,
    }


def revoke(token):
    if token.get("state") == "redeemed":
        raise TokenError(
            "a redeemed token cannot be revoked; revoke the granted access instead"
        )
    return {**token, "state": "revoked"}


def _self_check():
    token = validate_issue(
        {
            "scopes": ["enrollment", "broker_token"],
            "lifetime_seconds": 600,
            "node": "node-1",
            "single_use": True,
        },
        now=1000,
    )
    grant = redeem(token, "node-1", ["enrollment"], now=1100)
    assert grant["granted"] and grant["state"] == "redeemed"
    replay = redeem({**token, "state": "redeemed"}, "node-1", ["enrollment"], now=1101)
    assert not replay["granted"]
    widen = redeem(token, "node-1", ["store_access"], now=1100)
    assert not widen["granted"]
    print("fleet_init_token_policy self-check ok")


if __name__ == "__main__":
    _self_check()
