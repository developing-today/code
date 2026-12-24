#!/usr/bin/env python3
"""mcpx public-endpoint front-door guard (#13657).

The public door must serve discovery, RFC 7591 registration, an
owner-only Google-backed authorize leg, rotating tokens hashed at
rest, a machine bearer referenced by name only, identical behaviour
at / and /mcp, 401 with a resource_metadata pointer when
unauthenticated, and a bridge door that is service-token-only (no
public path to the laptop surface). Pure stdlib.
"""

from __future__ import annotations

_REQUIRED = (
    "discovery",
    "dynamic_registration",
    "authorize_owner_only",
    "google_identity",
    "token_rotation",
    "tokens_hashed_at_rest",
    "root_and_mcp_identical",
    "unauth_401_resource_metadata",
    "bridge_service_token_only",
)


def check_public_endpoint(cfg):
    """cfg: flags above plus bearer_ref / bearer_value. Sorted findings."""
    findings = [f"missing:{k}" for k in _REQUIRED if not cfg.get(k)]
    if cfg.get("bearer_value"):
        findings.append("bearer-by-value")
    if not cfg.get("bearer_ref"):
        findings.append("missing:bearer_ref")
    if cfg.get("bridge_public_path"):
        findings.append("bridge-public-path")
    if cfg.get("authorize_public_signup"):
        findings.append("authorize-public-signup")
    return sorted(set(findings))


def _self_check():
    ok = {k: True for k in _REQUIRED}
    ok["bearer_ref"] = "mcpx.machine-bearer"
    assert check_public_endpoint(ok) == []
    f = check_public_endpoint(
        dict(ok, bridge_service_token_only=False, bridge_public_path=True)
    )
    assert "missing:bridge_service_token_only" in f and "bridge-public-path" in f
    print("mcpx_public_endpoint_guard self-check ok")


if __name__ == "__main__":
    _self_check()
