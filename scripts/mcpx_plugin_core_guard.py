#!/usr/bin/env python3
"""Guard for #1861: mcpx harness-free plugin core + thin adapters.

Core must not import any harness; adapters import the core and must not
duplicate core logic; binary spawn is only the last discovery rung; the
socket transport must be portable (not Bun-only fetch).
"""

import json, sys

HARNESSES = {"opencode", "codex", "claude-code", "pi", "manus"}


def evaluate(cfg):
    f = []
    for imp in cfg.get("core_imports", []):
        if imp.split("/")[0].split(".")[0] in HARNESSES or imp in HARNESSES:
            f.append(f"core-imports-harness:{imp}")
    seen = set()
    for a in cfg.get("adapters", []):
        h = a.get("harness")
        if h not in HARNESSES:
            f.append(f"unknown-harness:{h}")
        if h in seen:
            f.append(f"duplicate-adapter:{h}")
        seen.add(h)
        if not a.get("imports_core"):
            f.append(f"adapter-not-using-core:{h}")
        if a.get("duplicates_core_logic"):
            f.append(f"adapter-duplicates-core:{h}")
        if a.get("lines", 0) > cfg.get("adapter_line_budget", 400):
            f.append(f"adapter-not-thin:{h}")
    for h in cfg.get("required_harnesses", []):
        if h not in seen:
            f.append(f"missing-adapter:{h}")
    rungs = cfg.get("discovery_rungs", [])
    for i, r in enumerate(rungs):
        if r == "spawn-binary" and i != len(rungs) - 1:
            f.append("binary-spawn-not-last-rung")
    if cfg.get("socket_transport") in ("bun-fetch", "bun-only"):
        f.append("nonportable-socket-transport")
    if not cfg.get("socket_transport"):
        f.append("socket-transport-undeclared")
    return sorted(set(f))


def main():
    if "--self-check" in sys.argv or len(sys.argv) == 1:
        ok = {
            "core_imports": ["net", "fs"],
            "adapters": [{"harness": "opencode", "imports_core": True, "lines": 120}],
            "required_harnesses": ["opencode"],
            "discovery_rungs": ["info-file", "socket", "spawn-binary"],
            "socket_transport": "unix-socket",
        }
        assert evaluate(ok) == [], evaluate(ok)
        print("mcpx_plugin_core_guard self-check ok")
        return 0
    print(json.dumps(evaluate(json.load(sys.stdin))))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
