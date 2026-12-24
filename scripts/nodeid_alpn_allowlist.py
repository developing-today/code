#!/usr/bin/env python3
"""Accept-side NodeId allowlist / per-ALPN authorization (#14720).

Pure core: iroh handshake authentication is not authorization. The
accepting endpoint authorizes from registry enrollment, per ALPN:
an authenticated but unenrolled NodeId is refused, a revoked
enrollment overrides any allowance, allowance for one ALPN never
implies another, and every refusal yields a log record naming the
NodeId and ALPN.
"""
from __future__ import annotations


class AllowlistError(ValueError):
    pass


def _name(value, field):
    if not isinstance(value, str) or not value.strip():
        raise AllowlistError(f"{field} must be a non-empty string")
    return value.strip()


def build_allowlist(enrollments):
    """Derive the allowlist from registry enrollment records.

    ``enrollments``: [{node_id, alpns:[...], revoked:bool}].
    Duplicate NodeIds are refused: the registry projection must be
    unambiguous before it can authorize anything.
    """
    if not isinstance(enrollments, list):
        raise AllowlistError("enrollments must be a list")
    allowlist = {}
    for record in enrollments:
        if not isinstance(record, dict):
            raise AllowlistError("enrollment must be an object")
        node_id = _name(record.get("node_id"), "node_id")
        if node_id in allowlist:
            raise AllowlistError(f"duplicate enrollment {node_id}")
        alpns = record.get("alpns")
        if not isinstance(alpns, list) or not alpns or \
                not all(isinstance(a, str) and a.strip()
                        for a in alpns):
            raise AllowlistError(
                f"enrollment {node_id} needs non-empty alpns")
        allowlist[node_id] = {
            "alpns": frozenset(a.strip() for a in alpns),
            "revoked": record.get("revoked") is True,
        }
    return allowlist


def authorize(allowlist, node_id, alpn, *, authenticated):
    """Accept-side decision for one inbound connection."""
    node_id = _name(node_id, "node_id")
    alpn = _name(alpn, "alpn")
    def refuse(reason):
        return {"allowed": False, "reason": reason,
                "log": {"event": "accept_refused",
                        "node_id": node_id, "alpn": alpn,
                        "reason": reason}}
    if authenticated is not True:
        return refuse("unauthenticated")
    record = allowlist.get(node_id)
    if record is None:
        # Handshake proved the NodeId; enrollment is what
        # authorizes it, and there is none.
        return refuse("unknown_node")
    if record["revoked"]:
        return refuse("revoked")
    if alpn not in record["alpns"]:
        return refuse("alpn_not_allowed")
    return {"allowed": True, "node_id": node_id, "alpn": alpn}


def _self_check():
    allowlist = build_allowlist([
        {"node_id": "n1", "alpns": ["fleet/1"]},
        {"node_id": "n2", "alpns": ["fleet/1"], "revoked": True},
    ])
    assert authorize(allowlist, "n1", "fleet/1",
                     authenticated=True)["allowed"]
    assert not authorize(allowlist, "n9", "fleet/1",
                         authenticated=True)["allowed"]
    assert not authorize(allowlist, "n2", "fleet/1",
                         authenticated=True)["allowed"]
    assert not authorize(allowlist, "n1", "other/1",
                         authenticated=True)["allowed"]
    print("nodeid_alpn_allowlist self-check ok")


if __name__ == "__main__":
    _self_check()
