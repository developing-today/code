#!/usr/bin/env python3
"""Capability gateway surface policy (#21533).

IdCapChain v2 capabilities bind over HTTP/REST and WebSocket
via sender-constrained proofs (RFC 9421 signatures or RFC
9449 DPoP; the proof core landed separately).  This core is
the gateway surface around it: /v1/graph/{query,deltas,
subscribe,records} for REST-only agents under depth-1
RoleBindings only, PolicySession budgets enforced per
session, every served request appended to a hash-chained
audit record, and the plain-web fragment gateway upgrading
to DPoP before it may act — a bearer fragment alone never
authorizes.  ActivityPub bridge traffic is read-only.
Pure decision core; route wiring stays with the umbrella.
"""

from __future__ import annotations

from dataclasses import dataclass

ROUTES = {
    "/v1/graph/query": "read",
    "/v1/graph/deltas": "read",
    "/v1/graph/subscribe": "read",
    "/v1/graph/records": "write",
}
PROOFS = ("rfc9421", "dpop")


@dataclass(frozen=True)
class Request:
    route: str
    proof: str  # rfc9421 | dpop | bearer-fragment | none
    binding_depth: int = 1
    session_spent: int = 0
    session_budget: int = 0
    cost: int = 1
    via_activitypub: bool = False
    audit_prev_hash: str = ""


def authorize(req: Request) -> tuple:
    """(allowed, reason).  Route, proof, depth, budget, bridge
    — a refusal names the binding rule."""
    if req.route not in ROUTES:
        return False, f"unknown gateway route: {req.route}"
    if req.proof == "bearer-fragment":
        return False, (
            "fragment must upgrade to DPoP before acting; bearer alone never authorizes"
        )
    if req.proof not in PROOFS:
        return False, f"sender-constrained proof required, got {req.proof}"
    if req.binding_depth != 1:
        return False, "gateway serves depth-1 RoleBindings only"
    if req.via_activitypub and ROUTES[req.route] == "write":
        return False, "ActivityPub bridge is read-only"
    if req.session_budget <= 0:
        return False, "PolicySession budget not declared"
    if req.cost < 0:
        return False, "negative cost refused"
    if req.session_spent + req.cost > req.session_budget:
        return False, "PolicySession budget exceeded"
    if not req.audit_prev_hash.strip():
        return False, "hash-chained audit record needs prev hash"
    return True, "within gateway policy"


def audit_link(prev_hash: str, record_hash: str) -> tuple:
    """(linked, reason).  Each audit record chains to its
    predecessor; a gap or fork breaks the chain loudly."""
    if not prev_hash.strip():
        return False, "missing prev hash"
    if not record_hash.strip():
        return False, "missing record hash"
    if prev_hash == record_hash:
        return False, "record cannot chain to itself"
    return True, "chained"


def _self_check() -> None:
    ok = Request("/v1/graph/query", "dpop", session_budget=10, audit_prev_hash="abc")
    assert authorize(ok)[0]
    frag = Request(
        "/v1/graph/query", "bearer-fragment", session_budget=10, audit_prev_hash="abc"
    )
    assert not authorize(frag)[0]
    deep = Request(
        "/v1/graph/query",
        "rfc9421",
        binding_depth=2,
        session_budget=10,
        audit_prev_hash="abc",
    )
    assert not authorize(deep)[0]
    over = Request(
        "/v1/graph/records",
        "dpop",
        session_spent=9,
        session_budget=10,
        cost=2,
        audit_prev_hash="abc",
    )
    assert not authorize(over)[0]
    assert audit_link("a", "b")[0]
    assert not audit_link("a", "a")[0]
    print("capability_gateway_policy self-check ok")


if __name__ == "__main__":
    _self_check()
