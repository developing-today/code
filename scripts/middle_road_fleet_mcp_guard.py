#!/usr/bin/env python3
"""Middle-road fleet MCP: basic fleet-itself MCP server for setups without code-mode; convergence rule (through mcpx where mcpx exists) preserved; no dynamic provider add/remove or exec runtime replication; surface re-pull/reconnect on change; code-mode listing fallback always available; dynamic attach by ID/URI with removable entries; boot orchestration exposes fleet/mcpx over graph only via declared auth. (#10405)."""


def evaluate(s):
    f = []
    if not s.get("basic_fleet_mcp_exists"):
        f.append("no-basic-fleet-mcp")
    if not s.get("convergence_through_mcpx"):
        f.append("convergence-rule-broken")
    if s.get("replicates_mcpx_dynamic_providers"):
        f.append("mcpx-replication")
    if not s.get("surface_refresh_on_change"):
        f.append("stale-surface-no-refresh")
    if not s.get("code_mode_fallback_available"):
        f.append("no-code-mode-fallback")
    if not s.get("dynamic_attach_by_id_or_uri"):
        f.append("no-dynamic-attach")
    if not s.get("attach_entries_removable_or_pinned"):
        f.append("attach-removal-undeclared")
    if not s.get("graph_exposure_auth_declared"):
        f.append("graph-exposure-auth-undeclared")
    return f


OK = {
    "basic_fleet_mcp_exists": True,
    "convergence_through_mcpx": True,
    "replicates_mcpx_dynamic_providers": False,
    "surface_refresh_on_change": True,
    "code_mode_fallback_available": True,
    "dynamic_attach_by_id_or_uri": True,
    "attach_entries_removable_or_pinned": True,
    "graph_exposure_auth_declared": True,
}


def _self_check():
    assert evaluate(OK) == []
    assert "no-basic-fleet-mcp" in evaluate(dict(OK, basic_fleet_mcp_exists=False))
    print("middle_road_fleet_mcp_guard self-check OK")


if __name__ == "__main__":
    _self_check()
