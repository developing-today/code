#!/usr/bin/env python3
"""Typed declarative UI DSL validation core (#21988 slice, id-ui v2).

Closed node-kind set (stringly-typed kinds refused), typed asset slots,
layout constraint checks, and per-platform degradation decisions. The
Roc DSL + renderer wiring stays on the umbrella.
"""

from __future__ import annotations

import json
import sys

KINDS = {
    "column",
    "row",
    "stack",
    "text",
    "button",
    "input",
    "image",
    "list",
    "scroll",
    "spacer",
    "divider",
}
CONTAINERS = {"column", "row", "stack", "list", "scroll"}
ASSET_TYPES = {"image", "icon", "font", "audio"}
PLATFORMS = {"web", "terminal", "android", "ios", "desktop"}
# kinds a platform cannot render natively -> named degradation
DEGRADE = {"terminal": {"image": "alt-text", "scroll": "paginate"}}


def validate(node: dict, path: str = "$") -> list[str]:
    errors = []
    kind = node.get("kind")
    if kind not in KINDS:
        return [f"{path}: unknown kind {kind!r} (closed set)"]
    children = node.get("children", [])
    if children and kind not in CONTAINERS:
        errors.append(f"{path}: {kind} may not have children")
    if kind == "text" and not isinstance(node.get("value"), str):
        errors.append(f"{path}: text requires string value")
    if kind == "button" and not node.get("msg"):
        errors.append(f"{path}: button requires msg (typed event)")
    if kind == "input" and node.get("input_type") not in (
        None,
        "text",
        "number",
        "secret",
    ):
        errors.append(f"{path}: bad input_type")
    slot = node.get("asset")
    if slot is not None:
        if slot.get("type") not in ASSET_TYPES:
            errors.append(f"{path}: asset type {slot.get('type')!r} not in closed set")
        if not slot.get("id"):
            errors.append(f"{path}: asset slot requires content id")
    flex = node.get("flex")
    if flex is not None and not (isinstance(flex, (int, float)) and flex >= 0):
        errors.append(f"{path}: flex must be >= 0")
    for i, child in enumerate(children):
        errors += validate(child, f"{path}.{kind}[{i}]")
    return errors


def degrade(node: dict, platform: str) -> dict:
    if platform not in PLATFORMS:
        raise ValueError(f"unknown platform {platform!r}")
    subs = DEGRADE.get(platform, {})
    out = dict(node)
    if out.get("kind") in subs:
        out = {
            **out,
            "kind": "text",
            "value": out.get("alt", f"[{node['kind']}]"),
            "degraded_from": node["kind"],
            "degradation": subs[node["kind"]],
        }
        out.pop("children", None)
        return out
    if "children" in out:
        out["children"] = [degrade(c, platform) for c in out["children"]]
    return out


def self_check() -> dict:
    tree = {
        "kind": "column",
        "children": [{"kind": "text", "value": "hi"}, {"kind": "button", "msg": "Go"}],
    }
    assert validate(tree) == []
    assert validate({"kind": "marquee"})
    return {"ok": True, "kinds": len(KINDS)}


if __name__ == "__main__":
    print(json.dumps(self_check()))
    sys.exit(0)
