#!/usr/bin/env python3
"""Session capability panel guard (#9474).

Panel shows session capability with adapter discovery; proof of
capability separated from request state (requested != proven);
live directions/status report/agent request are typed operations
with receipts; stale status labelled, never presented fresh;
unauthorized direction refused; capability unknown named, not
assumed present.
"""

OPS = ("live-directions", "status-report", "agent-request")


def evaluate(s):
    f = []
    if not s.get("adapter_discovery"):
        f.append("no-adapter-discovery")
    if s.get("proof_conflated_with_request"):
        f.append("proof-conflated-with-request")
    for o in OPS:
        if o not in (s.get("operations") or []):
            f.append("operation-missing:" + o)
    if not s.get("receipts"):
        f.append("no-operation-receipts")
    if s.get("stale_status_as_fresh"):
        f.append("stale-status-as-fresh")
    if s.get("unauthorized_direction_allowed"):
        f.append("unauthorized-direction-allowed")
    if s.get("unknown_capability_assumed"):
        f.append("unknown-capability-assumed")
    return f


OK = {
    "adapter_discovery": True,
    "proof_conflated_with_request": False,
    "operations": list(OPS),
    "receipts": True,
    "stale_status_as_fresh": False,
    "unauthorized_direction_allowed": False,
    "unknown_capability_assumed": False,
}


def _self_check():
    assert evaluate(OK) == []
    assert "stale-status-as-fresh" in evaluate(dict(OK, stale_status_as_fresh=True))
    print("session_capability_panel_guard self-check OK")


if __name__ == "__main__":
    _self_check()
