#!/usr/bin/env python3
"""Native TUI shell policy core (#1071).

Pure policy for a ratatui-class TUI on the Phase 13 shell contract
(#783): the TUI implements the shell contract (panels, intents,
chat) and adds native filesystem access plus a kitty-graphics blob
path. The server sends intents and bytes, never a raw terminal
stream; an uncached blob rides inline with its draw intent so
rendering never pays a second round trip. Modes are local (no
server) or iroh-remote (never SSH).
"""

from __future__ import annotations

PANELS = ("selector", "room", "chat")
MODES = ("local", "iroh-remote")
# What the TUI adds beyond the shell contract it implements.
ADDS = ("native-filesystem", "kitty-blob-draw", "local-no-server")


class TuiError(ValueError):
    pass


def layout(columns):
    """Three panels when wide; below 72 cols only the focused room
    panel shows, selector/chat become overlays (never squeezed)."""
    if not isinstance(columns, int) or columns <= 0:
        raise TuiError("columns must be a positive int")
    if columns >= 120:
        return {"selector": 32, "room": columns - 64, "chat": 32, "overlays": []}
    if columns >= 72:
        return {"selector": 24, "room": columns - 48, "chat": 24, "overlays": []}
    return {"selector": 0, "room": columns, "chat": 0, "overlays": ["selector", "chat"]}


def draw_intent(blob_id, x, y, width, height, cached, inline_bytes=None):
    """Validate a draw-blob intent. Uncached blobs must carry their
    bytes inline (no second round trip); cached blobs must not
    re-send bytes."""
    if not blob_id or not isinstance(blob_id, str):
        raise TuiError("blob_id required")
    if min(x, y) < 0 or min(width, height) <= 0:
        raise TuiError("geometry must be non-negative origin, positive size")
    if cached and inline_bytes:
        raise TuiError("cached blob must not re-send bytes")
    if not cached and not inline_bytes:
        raise TuiError("uncached blob must ride inline; a fetch round trip is refused")
    return {
        "intent": "draw-blob",
        "blob": blob_id,
        "x": x,
        "y": y,
        "w": width,
        "h": height,
        "protocol": "kitty",
        "inline": bool(inline_bytes),
    }


def session_mode(requested, server_reachable):
    """Local always works without a server; iroh-remote needs a
    reachable peer. SSH is not a mode."""
    if requested not in MODES:
        raise TuiError(f"unknown mode {requested!r}; modes are {MODES}")
    if requested == "iroh-remote" and not server_reachable:
        return {
            "mode": "local",
            "degraded": True,
            "reason": "iroh peer unreachable; local-first fallback",
        }
    return {"mode": requested, "degraded": False}


def contract_relation():
    return {
        "implements": "phase-13-shell-contract (#783)",
        "adds": list(ADDS),
        "panels": list(PANELS),
    }


def _self_check():
    assert layout(160)["room"] == 96
    assert layout(60)["overlays"] == ["selector", "chat"]
    assert draw_intent("b1", 64, 16, 256, 256, False, b"png")["inline"]
    assert session_mode("iroh-remote", False)["mode"] == "local"
    print("tui_shell_policy self-check ok")


if __name__ == "__main__":
    _self_check()
