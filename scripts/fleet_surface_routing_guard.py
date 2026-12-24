#!/usr/bin/env python3
"""One fleet surface routing guard core (#10389).

Pure core: automation calls OpenCode/OpenChamber/ID/mcpx through
fleet subcommands, fleet auto-resolves where to talk (standard
port/socket on the host), an explicit flag overrides, raw mode is
always an explicit override, and credentials are populated
automatically without ever being logged.
"""
from __future__ import annotations

SERVICES = {
    "opencode": {"kind": "http", "default_port": 4096},
    "openchamber": {"kind": "http", "default_port": 3000},
    "id": {"kind": "binary", "default_port": None},
    "mcpx": {"kind": "binary", "default_port": None},
}


class SurfaceError(ValueError):
    pass


def resolve(service, host="localhost", port=None, socket=None,
            endpoint_path=None):
    """Auto-resolution is the default; a specific flag overrides
    it. Custom endpoint paths from settings are used raw."""
    if service not in SERVICES:
        raise SurfaceError(f"unknown fleet surface {service!r}")
    spec = SERVICES[service]
    if socket:
        return {"service": service, "transport": "socket",
                "socket": socket, "source": "explicit"}
    if spec["kind"] == "binary":
        return {"service": service, "transport": "binary",
                "host": host, "source": "auto"}
    chosen_port = port if port is not None else spec["default_port"]
    if not isinstance(chosen_port, int) \
            or isinstance(chosen_port, bool) \
            or not 1 <= chosen_port <= 65535:
        raise SurfaceError("port out of bound")
    path = endpoint_path or "/"
    if not isinstance(path, str) or not path.startswith("/"):
        raise SurfaceError("endpoint path is used raw, must be /…")
    return {"service": service, "transport": "http",
            "url": f"http://{host}:{chosen_port}{path}",
            "source": "explicit" if port is not None
                      or endpoint_path else "auto"}


def call_plan(service, args, raw=False, raw_body=None,
              endpoint_path=None, **resolve_kw):
    """Pass-through preserves args; raw mode (explicit endpoint,
    raw body, explicit flag) always exists as an override and
    must be asked for explicitly."""
    if not isinstance(args, (list, tuple)):
        raise SurfaceError("args pass through as a list")
    target = resolve(service, endpoint_path=endpoint_path,
                     **resolve_kw)
    if raw:
        if raw_body is None and not endpoint_path:
            raise SurfaceError(
                "raw mode names its endpoint or body explicitly")
        return {"target": target, "args": list(args),
                "raw": True, "raw_body": raw_body}
    return {"target": target, "args": list(args), "raw": False}


def credential_plan(service, caller_supplied=None):
    """Credentials are populated automatically and the caller can
    skip those fields; values are never logged or echoed."""
    if service not in SERVICES:
        raise SurfaceError(f"unknown fleet surface {service!r}")
    return {"service": service,
            "source": "caller" if caller_supplied else "auto",
            "log_value": False}


def direct_call_decision(service, via):
    """Automation goes through the fleet surface; a direct call
    bypassing it is refused so resolution stays in one place."""
    if service not in SERVICES:
        raise SurfaceError(f"unknown fleet surface {service!r}")
    if via != "fleet":
        return {"allowed": False,
                "reason": f"call {service} through fleet, "
                          "not directly"}
    return {"allowed": True, "service": service}


def _self_check():
    assert resolve("opencode")["url"] == \
        "http://localhost:4096/"
    assert resolve("opencode", port=9999)["source"] == "explicit"
    assert resolve("id")["transport"] == "binary"
    assert not direct_call_decision("mcpx", "direct")["allowed"]
    print("fleet_surface_routing_guard self-check ok")


if __name__ == "__main__":
    _self_check()
