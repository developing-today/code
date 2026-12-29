#!/usr/bin/env python3
"""Asset Slot Contract core (#21983, IDEA-0606/0607).

Pure, host-side validation of app-declared named asset slots before an
opaque handle is passed to a (pure, deterministic) guest: format,
dimension, grid, byte-ceiling, alpha-coverage and WCAG-contrast
constraints, plus the 3-scope visibility rules (local-only /
opt-in-peers / world-broadcast). No decoding, fetch or installation
wiring — the host measures the asset and hands this core the facts.
"""

import hashlib
import json
import re

SCOPES = ("local-only", "opt-in-peers", "world-broadcast")
AUDIENCES = ("local", "peer", "world")
_NAME = re.compile(r"^[a-z][a-z0-9_-]{0,63}$")
_HEX = re.compile(r"^#[0-9a-fA-F]{6}$")


def _luminance(hex_color):
    if not _HEX.match(hex_color or ""):
        raise ValueError(f"not a #rrggbb colour: {hex_color!r}")
    channels = [int(hex_color[i : i + 2], 16) / 255.0 for i in (1, 3, 5)]
    linear = [
        c / 12.92 if c <= 0.03928 else ((c + 0.055) / 1.055) ** 2.4 for c in channels
    ]
    return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]


def contrast_ratio(foreground, background):
    """WCAG 2.x contrast ratio, in [1.0, 21.0]."""
    hi, lo = sorted((_luminance(foreground), _luminance(background)), reverse=True)
    return (hi + 0.05) / (lo + 0.05)


def validate_spec(spec):
    """Findings for a malformed slot declaration itself."""
    findings = []
    if not _NAME.match(spec.get("name") or ""):
        findings.append("slot name must match ^[a-z][a-z0-9_-]{0,63}$")
    if spec.get("scope") not in SCOPES:
        findings.append(f"scope must be one of {SCOPES}")
    if not spec.get("formats"):
        findings.append("at least one allowed format is required")
    for key in ("max_bytes", "max_width", "max_height"):
        value = spec.get(key)
        if value is not None and (not isinstance(value, int) or value <= 0):
            findings.append(f"{key} must be a positive integer")
    grid = spec.get("grid")
    if grid is not None and (not isinstance(grid, int) or grid <= 0):
        findings.append("grid must be a positive integer")
    alpha = spec.get("alpha_coverage")
    if alpha is not None:
        lo, hi = alpha
        if not (0.0 <= lo <= hi <= 1.0):
            findings.append("alpha_coverage must satisfy 0 <= lo <= hi <= 1")
    ratio = spec.get("min_contrast")
    if ratio is not None and not (1.0 <= ratio <= 21.0):
        findings.append("min_contrast must be within [1.0, 21.0]")
    return findings


def validate_asset(spec, asset):
    """Findings for a measured asset against its slot contract."""
    findings = validate_spec(spec)
    if findings:
        return findings
    if asset.get("format") not in spec["formats"]:
        findings.append(f"format {asset.get('format')!r} not in {spec['formats']}")
    if spec.get("max_bytes") is not None and asset.get("bytes", 0) > spec["max_bytes"]:
        findings.append(
            f"bytes {asset.get('bytes')} exceeds ceiling {spec['max_bytes']}"
        )
    for dim, cap in (("width", "max_width"), ("height", "max_height")):
        value = asset.get(dim)
        if value is not None and value <= 0:
            findings.append(f"{dim} must be positive")
        elif spec.get(cap) is not None and (value or 0) > spec[cap]:
            findings.append(f"{dim} {value} exceeds ceiling {spec[cap]}")
    grid = spec.get("grid")
    if grid:
        for dim in ("width", "height"):
            value = asset.get(dim)
            if value is not None and value % grid != 0:
                findings.append(f"{dim} {value} is off the {grid}px grid")
    alpha = spec.get("alpha_coverage")
    if alpha is not None:
        coverage = asset.get("alpha_coverage")
        if coverage is None or not (alpha[0] <= coverage <= alpha[1]):
            findings.append(
                f"alpha coverage {coverage} outside [{alpha[0]}, {alpha[1]}]"
            )
    if spec.get("min_contrast") is not None:
        fg, bg = asset.get("foreground"), asset.get("background")
        if not fg or not bg:
            findings.append("contrast check needs foreground and background")
        elif contrast_ratio(fg, bg) < spec["min_contrast"]:
            findings.append(
                f"contrast {contrast_ratio(fg, bg):.2f} below {spec['min_contrast']}"
            )
    return findings


def visible_to(scope, audience, opted_in=False):
    """3-scope visibility: local-only never leaves the device;
    opt-in-peers reaches only peers who opted in; world-broadcast
    reaches everyone. The local audience always sees its own slots."""
    if scope not in SCOPES:
        raise ValueError(f"unknown scope {scope!r}")
    if audience not in AUDIENCES:
        raise ValueError(f"unknown audience {audience!r}")
    if audience == "local":
        return True
    if scope == "local-only":
        return False
    if scope == "opt-in-peers":
        return audience == "peer" and bool(opted_in)
    return True


def issue_handle(spec, asset, audience, opted_in=False):
    """Opaque deterministic handle, or None when the asset fails its
    contract or the audience may not see the slot. The guest receives
    only this handle, never the asset bytes or its origin."""
    if validate_asset(spec, asset):
        return None
    if not visible_to(spec["scope"], audience, opted_in):
        return None
    payload = json.dumps(
        {
            "slot": spec["name"],
            "digest": asset.get("digest"),
            "format": asset.get("format"),
        },
        sort_keys=True,
        separators=(",", ":"),
    )
    return "slot:" + hashlib.sha256(payload.encode()).hexdigest()[:32]


if __name__ == "__main__":
    spec = {
        "name": "hero",
        "scope": "opt-in-peers",
        "formats": ["png"],
        "max_bytes": 1_000_000,
        "max_width": 1024,
        "max_height": 1024,
        "grid": 8,
        "alpha_coverage": [0.0, 0.5],
        "min_contrast": 4.5,
    }
    asset = {
        "format": "png",
        "bytes": 42_000,
        "width": 512,
        "height": 256,
        "alpha_coverage": 0.1,
        "foreground": "#000000",
        "background": "#ffffff",
        "digest": "sha256:demo",
    }
    assert validate_asset(spec, asset) == []
    assert issue_handle(spec, asset, "peer", opted_in=True)
    assert issue_handle(spec, asset, "world") is None
    print("asset_slot_contract: ok")
