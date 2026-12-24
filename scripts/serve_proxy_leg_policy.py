#!/usr/bin/env python3
"""Serve-proxy leg policy core (#14918).

Remaining protocol surface after the codec and mux-credit
slices: TLS 1.3/TCP legs over HTTP CONNECT, WebSocket binary
adapter where CONNECT is denied, both carrying the same typed
frames; control streams never queue behind DATA; keepalive
PING after 25s (+-20% jitter), dead after three unanswered
PINGs, silent legs close into the resume window.  The proxy
forwards ciphertext only -- it never holds plaintext.
"""

from __future__ import annotations

LEG_CLASSES = ("connect", "websocket")
STREAM_CLASSES = ("control", "interactive", "bulk")  # priority order
PING_AFTER_S = 25
DEAD_AFTER_UNANSWERED = 3


def choose_leg(*, connect_allowed: bool) -> str:
    return "connect" if connect_allowed else "websocket"


def schedule(pending: list) -> list:
    """Order pending (stream_class, seq) frames; control first."""
    for cls, _ in pending:
        if cls not in STREAM_CLASSES:
            raise ValueError(f"unknown stream class: {cls}")
    rank = {c: i for i, c in enumerate(STREAM_CLASSES)}
    return sorted(pending, key=lambda f: (rank[f[0]], f[1]))


def ping_due(*, idle_s: float, jitter_frac: float = 0.0) -> bool:
    if not -0.2 <= jitter_frac <= 0.2:
        raise ValueError("jitter beyond +-20%")
    return idle_s >= PING_AFTER_S * (1 + jitter_frac)


def leg_state(*, unanswered_pings: int, silent: bool) -> str:
    if unanswered_pings >= DEAD_AFTER_UNANSWERED:
        return "dead-resume-window"
    if silent:
        return "silent-resume-window"
    return "live"


def forward(frame: dict) -> dict:
    if frame.get("plaintext") is not None:
        raise ValueError("proxy forwards ciphertext only")
    if frame.get("leg") not in LEG_CLASSES:
        raise ValueError("unknown leg class")
    return {"leg": frame["leg"], "ciphertext": frame["ciphertext"]}


def _self_check() -> None:
    assert choose_leg(connect_allowed=False) == "websocket"
    assert schedule([("bulk", 1), ("control", 9)])[0][0] == "control"
    assert ping_due(idle_s=25) and not ping_due(idle_s=10)
    assert leg_state(unanswered_pings=3, silent=False) == "dead-resume-window"
    print("serve_proxy_leg_policy self-check PASS")


if __name__ == "__main__":
    _self_check()
