#!/usr/bin/env python3
"""Guard for #5756: multiplexed persistent streams over one tunnel.

Replaces HTTP-per-call + pool-of-50: one (or few) connections, many
streams, bounded in-flight, head-of-line isolation, reconnect backoff,
and no silent fallback to per-call connections.
"""

import json, sys


def evaluate(cfg):
    f = []
    if cfg.get("mode") == "http-per-call":
        f.append("http-per-call-not-multiplexed")
    if not cfg.get("multiplexed"):
        f.append("multiplexing-undeclared")
    conns = cfg.get("connections", 0)
    if conns <= 0:
        f.append("connection-count-undeclared")
    if conns > cfg.get("max_connections", 4):
        f.append("connection-pool-too-large")
    if not cfg.get("max_inflight_streams"):
        f.append("inflight-unbounded")
    if cfg.get("max_inflight_streams", 0) > cfg.get("inflight_ceiling", 256):
        f.append("inflight-ceiling-exceeded")
    if not cfg.get("head_of_line_isolation"):
        f.append("head-of-line-blocking")
    if not cfg.get("reconnect_backoff"):
        f.append("reconnect-without-backoff")
    if cfg.get("fallback") == "per-call" and not cfg.get("fallback_alarmed"):
        f.append("silent-per-call-fallback")
    if cfg.get("stream_deadline_ms") is None:
        f.append("stream-deadline-undeclared")
    return sorted(set(f))


def main():
    if "--self-check" in sys.argv or len(sys.argv) == 1:
        ok = {
            "mode": "mux",
            "multiplexed": True,
            "connections": 1,
            "max_inflight_streams": 128,
            "head_of_line_isolation": True,
            "reconnect_backoff": True,
            "stream_deadline_ms": 30000,
        }
        assert evaluate(ok) == [], evaluate(ok)
        print("multiplexed_stream_pool_guard self-check ok")
        return 0
    print(json.dumps(evaluate(json.load(sys.stdin))))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
