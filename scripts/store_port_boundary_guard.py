#!/usr/bin/env python3
"""Guard core for #22070 (lane KU)."""

PORTS = {
    "record",
    "blob",
    "event",
    "world",
    "object-bucket",
    "message-stream",
    "transport",
}


def audit(adapter):
    f = []
    ports = adapter.get("ports") or []
    if len(ports) != 1:
        f.append("adapter must serve exactly one port")
    for p in ports:
        if p not in PORTS:
            f.append(f"unknown port {p}")
    if adapter.get("emulates_weaker"):
        f.append("silent weaker emulation forbidden")
    if adapter.get("unsupported") and not adapter.get("structured_unsupported"):
        f.append("unsupported must be structured")
    if adapter.get("flattened"):
        f.append("ports must not be flattened")
    return f


def self_check():
    assert audit({"ports": ["record"]}) == []
    assert audit({"ports": ["record", "blob"]})


if __name__ == "__main__":
    self_check()
    print("store_port_boundary_guard self-check OK")
