#!/usr/bin/env python3
"""Typed Roc CapReq/CapResult module generation core (#21984 slice).

Pure generation from provider-registry entries: closed CapReq/CapResult
unions in deterministic order, optional capabilities forced to declare a
refusal path, purity level carried as a comment annotation. Composer
wiring stays on the umbrella.
"""

from __future__ import annotations

import json
import re
import sys

_NAME = re.compile(r"^[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*)*$")
PURITY_LEVELS = ("L1", "L2", "L3", "L4", "L5", "L6")


def _tag(name: str) -> str:
    """net.connect -> NetConnect (Roc union tag)."""
    return "".join(part.capitalize() for part in re.split(r"[._]", name) if part)


def validate_entries(entries) -> list:
    seen = set()
    out = []
    for e in entries:
        name = e.get("name")
        if not isinstance(name, str) or not _NAME.match(name):
            raise ValueError(f"invalid capability name: {name!r}")
        if name in seen:
            raise ValueError(f"duplicate capability: {name}")
        seen.add(name)
        purity = e.get("purity")
        if purity not in PURITY_LEVELS:
            raise ValueError(f"{name}: purity must be one of {PURITY_LEVELS}")
        optional = bool(e.get("optional", False))
        if optional and not e.get("refusal"):
            raise ValueError(
                f"{name}: optional capability must declare refusal handling"
            )
        out.append(
            {
                "name": name,
                "purity": purity,
                "optional": optional,
                "refusal": e.get("refusal"),
            }
        )
    return sorted(out, key=lambda e: e["name"])


def generate(entries, module: str = "CapReq") -> str:
    if not re.match(r"^[A-Z][A-Za-z0-9]*$", module):
        raise ValueError(f"invalid module name: {module!r}")
    caps = validate_entries(entries)
    if not caps:
        raise ValueError("empty registry generates nothing")
    lines = [
        f"module [{module}, CapResult]",
        "",
        "# Generated from PROVIDER_REGISTRY; do not edit by hand.",
        "",
        f"{module} : [",
    ]
    for c in caps:
        lines.append(
            f"    {_tag(c['name'])}, # {c['name']} purity={c['purity']}"
            + (" optional" if c["optional"] else "")
        )
    lines += ["]", "", "CapResult : ["]
    for c in caps:
        lines.append(f"    {_tag(c['name'])}Ok,")
        if c["optional"]:
            lines.append(f"    {_tag(c['name'])}Refused, # {c['refusal']}")
    lines.append("]")
    return "\n".join(lines) + "\n"


def self_check() -> dict:
    text = generate(
        [
            {
                "name": "net.connect",
                "purity": "L5",
                "optional": True,
                "refusal": "fall back to offline queue",
            },
            {"name": "clock.now", "purity": "L2"},
        ]
    )
    assert "NetConnectRefused" in text and "ClockNow," in text
    assert text.index("ClockNow") < text.index("NetConnect")  # sorted
    try:
        generate([{"name": "Bad Name", "purity": "L1"}])
    except ValueError:
        pass
    else:  # pragma: no cover
        raise AssertionError("invalid name accepted")
    return {"ok": True}


if __name__ == "__main__":
    print(json.dumps(self_check()))
    sys.exit(0)
