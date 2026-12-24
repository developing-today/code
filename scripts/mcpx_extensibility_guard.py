#!/usr/bin/env python3
"""mcpx extensibility guard (developing-today/code#1885).

Policy core: MCP is the extension contract, /v1 is the capability
surface, the process boundary is the isolation boundary. No private
surface: an extension may call every declared /v1 operation; anything
undeclared is a backlog row, never a private hook. Nothing loads
extension code into the daemon (no plugin.Open). Wiring stays open.
"""

from __future__ import annotations

KINDS = {"adapter", "recipe", "plugin", "upstream-server"}


def audit_extension(ext: dict, declared_ops: set) -> list[str]:
    findings = []
    if ext.get("kind") not in KINDS:
        findings.append(f"unknown extension kind: {ext.get('kind')!r}")
    if ext.get("loads_in_process") or ext.get("uses_plugin_open"):
        findings.append(
            "extension code must not load into the daemon (no plugin.Open); process boundary is the isolation boundary"
        )
    if not ext.get("manifest"):
        findings.append("a plugin is a servers entry with a manifest")
    for op in ext.get("calls") or []:
        if op not in declared_ops:
            findings.append(
                f"undeclared /v1 operation {op!r}: missing backlog row, not a private surface"
            )
    if ext.get("private_surface"):
        findings.append("there is no private surface; declare it in /v1 or drop it")
    if ext.get("kind") == "plugin" and not ext.get("servers_entry"):
        findings.append("plugin must attach as a servers entry")
    return findings


def audit_hook(hook: dict, event_bus_events: set) -> list[str]:
    findings = []
    if hook.get("event") not in event_bus_events:
        findings.append(
            f"hook event {hook.get('event')!r} is not on the existing event bus"
        )
    if hook.get("runs_in_daemon"):
        findings.append("hooks are config entries over the event bus, not daemon code")
    if not hook.get("config_entry"):
        findings.append("a hook is a config entry")
    return findings


def indistinguishable(extensions: list[dict]) -> list[str]:
    """Once loaded, kinds must present the same surface shape."""
    findings, shapes = [], {}
    for ext in extensions:
        shape = tuple(sorted(ext.get("surface") or []))
        shapes.setdefault(shape, []).append(ext.get("name"))
    if len(shapes) > 1:
        findings.append(
            f"loaded extensions present differing surfaces: {sorted(shapes.values())}"
        )
    return findings


def _self_check() -> None:
    ok = {
        "kind": "plugin",
        "manifest": True,
        "servers_entry": True,
        "calls": ["tools/list"],
    }
    assert audit_extension(ok, {"tools/list"}) == []
    assert audit_extension({**ok, "uses_plugin_open": True}, {"tools/list"})
    assert (
        audit_hook({"event": "tool.called", "config_entry": True}, {"tool.called"})
        == []
    )
    print("mcpx_extensibility_guard self-check OK")


if __name__ == "__main__":
    _self_check()
