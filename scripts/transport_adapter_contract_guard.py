#!/usr/bin/env python3
"""Transport adapter contract: every carrier declares level (read/bidirectional/write-capable/sync-equivalent); asymmetric send/receive paths first-class; addressing and auth gating declared per adapter; no carrier invents its own message shape outside the contract; sync-equivalent claims need bundle/grant semantics; new carriers plug into the head contract. (#13929)."""


def evaluate(s):
    f = []
    if not s.get("carrier_level_declared"):
        f.append("carrier-level-undeclared")
    if not s.get("asymmetric_paths_supported"):
        f.append("asymmetric-routing-unsupported")
    if not s.get("addressing_declared"):
        f.append("addressing-undeclared")
    if not s.get("auth_gating_declared"):
        f.append("auth-gating-undeclared")
    if not s.get("message_shape_in_contract"):
        f.append("carrier-invents-message-shape")
    if not s.get("sync_claim_has_bundle_semantics"):
        f.append("sync-claim-without-semantics")
    if not s.get("plugs_into_head_contract"):
        f.append("carrier-bypasses-head-contract")
    if s.get("level_overstated"):
        f.append("carrier-level-overstated")
    return f


OK = {
    "carrier_level_declared": True,
    "asymmetric_paths_supported": True,
    "addressing_declared": True,
    "auth_gating_declared": True,
    "message_shape_in_contract": True,
    "sync_claim_has_bundle_semantics": True,
    "plugs_into_head_contract": True,
    "level_overstated": False,
}


def _self_check():
    assert evaluate(OK) == []
    assert "carrier-level-undeclared" in evaluate(
        dict(OK, carrier_level_declared=False)
    )
    print("transport_adapter_contract_guard self-check OK")


if __name__ == "__main__":
    _self_check()
