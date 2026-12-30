#!/usr/bin/env python3
"""QUIC Opus / MoQ live-voice transport policy core (#22034 slice).

Pure decisions: Opus bitrate ladder from loss/RTT, jitter-buffer sizing,
FEC/redundancy enablement, and the mesh-to-SFU scaling threshold. The
transport itself stays on the umbrella.
"""

from __future__ import annotations

import json
import sys

LADDER_KBPS = (6, 12, 16, 24, 32, 48, 64)
MESH_MAX_PEERS = 6


def bitrate_kbps(loss_pct: float, rtt_ms: float, ceiling_kbps: int = 64) -> int:
    if not 0 <= loss_pct <= 100 or rtt_ms < 0:
        raise ValueError("bad link stats")
    if loss_pct >= 20 or rtt_ms >= 600:
        target = 6
    elif loss_pct >= 10 or rtt_ms >= 400:
        target = 12
    elif loss_pct >= 5 or rtt_ms >= 250:
        target = 24
    elif loss_pct >= 2 or rtt_ms >= 150:
        target = 32
    else:
        target = 48
    allowed = [b for b in LADDER_KBPS if b <= ceiling_kbps]
    if not allowed:
        raise ValueError("ceiling below ladder floor")
    return min(target, max(allowed)) if target > max(allowed) else target


def jitter_buffer_ms(rtt_ms: float, jitter_ms: float) -> int:
    """Bounded: at least 20 ms, at most 200 ms (latency budget)."""
    return int(max(20, min(200, rtt_ms / 2 + 3 * jitter_ms)))


def fec_enabled(loss_pct: float, bitrate: int) -> bool:
    """In-band FEC only pays above 2% loss and never at the floor rung,
    where its overhead would starve the primary stream."""
    return loss_pct >= 2 and bitrate > LADDER_KBPS[0]


def topology(peer_count: int, uplink_kbps: int, per_peer_kbps: int) -> dict:
    if peer_count < 1:
        raise ValueError("peer_count")
    mesh_cost = max(0, peer_count - 1) * per_peer_kbps
    use_sfu = peer_count > MESH_MAX_PEERS or mesh_cost > uplink_kbps
    return {
        "mode": "sfu" if use_sfu else "mesh",
        "mesh_uplink_kbps": mesh_cost,
        "sfu_uplink_kbps": per_peer_kbps,
    }


def plan(
    loss_pct: float, rtt_ms: float, jitter_ms: float, peers: int, uplink_kbps: int
) -> dict:
    br = bitrate_kbps(loss_pct, rtt_ms)
    return {
        "bitrate_kbps": br,
        "jitter_buffer_ms": jitter_buffer_ms(rtt_ms, jitter_ms),
        "fec": fec_enabled(loss_pct, br),
        **topology(peers, uplink_kbps, br),
    }


def self_check() -> dict:
    assert bitrate_kbps(0, 40) == 48 and bitrate_kbps(25, 40) == 6
    assert topology(3, 1000, 32)["mode"] == "mesh"
    assert topology(9, 100000, 32)["mode"] == "sfu"
    return {"ok": True}


if __name__ == "__main__":
    print(json.dumps(self_check()))
    sys.exit(0)
