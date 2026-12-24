#!/usr/bin/env python3
"""TCP WSopt/TSopt negotiation check for high-BDP paths (#25046).

Window scaling (RFC 7323) only takes effect when BOTH endpoints send the
option in their SYN; the shift is capped at 14 and the unscaled window
field at 65535, so the largest usable window is 65535 << 14 (~1 GiB).
Timestamps likewise require both sides, and PAWS depends on them.  On a
high bandwidth-delay-product path an unscaled or under-scaled window
caps throughput at window/RTT regardless of link speed -- this module
computes the required shift and flags negotiations that cannot fill
the pipe.
"""

from __future__ import annotations

import json
import math
import sys

MAX_SHIFT = 14
MAX_UNSCALED_WINDOW = 65535


def required_shift(bdp_bytes: float) -> int:
    """Smallest shift whose max window covers the BDP (capped at 14)."""
    if bdp_bytes <= MAX_UNSCALED_WINDOW:
        return 0
    return min(MAX_SHIFT, math.ceil(math.log2(bdp_bytes / MAX_UNSCALED_WINDOW)))


def evaluate(
    *,
    bandwidth_mbps: float,
    rtt_ms: float,
    local_wscale: int | None,
    remote_wscale: int | None,
    local_timestamps: bool,
    remote_timestamps: bool,
) -> dict:
    bdp = bandwidth_mbps * 1e6 / 8 * rtt_ms / 1000
    findings: list[dict] = []

    def add(sev, code, msg):
        findings.append({"severity": sev, "code": code, "message": msg})

    for side, shift in (("local", local_wscale), ("remote", remote_wscale)):
        if shift is not None and not (0 <= shift <= MAX_SHIFT):
            add(
                "error",
                "wscale-out-of-range",
                f"{side} window scale shift {shift} outside 0..{MAX_SHIFT}",
            )
    scaling = local_wscale is not None and remote_wscale is not None
    if not scaling and bdp > MAX_UNSCALED_WINDOW:
        add(
            "error",
            "wscale-not-negotiated",
            "window scaling requires the option in both SYNs; without it "
            f"the window caps at {MAX_UNSCALED_WINDOW} bytes on a "
            f"{bdp:.0f}-byte BDP path",
        )
    effective_shift = min(local_wscale, remote_wscale) if scaling else 0
    effective_shift = max(0, min(MAX_SHIFT, effective_shift or 0))
    max_window = MAX_UNSCALED_WINDOW << effective_shift
    need = required_shift(bdp)
    if scaling and effective_shift < need:
        add(
            "error",
            "wscale-undersized",
            f"negotiated shift {effective_shift} gives max window "
            f"{max_window} bytes < BDP {bdp:.0f}; need shift >= {need}",
        )
    if bdp > (MAX_UNSCALED_WINDOW << MAX_SHIFT):
        add(
            "warning",
            "bdp-beyond-wscale",
            "BDP exceeds the 1 GiB window-scaling ceiling; throughput "
            "will be window-limited even at shift 14",
        )
    timestamps = local_timestamps and remote_timestamps
    if local_timestamps != remote_timestamps:
        add(
            "warning",
            "tsopt-asymmetric",
            "timestamps offered by one side only: TSopt disabled, PAWS unavailable",
        )
    elif not timestamps and bdp > MAX_UNSCALED_WINDOW:
        add(
            "warning",
            "tsopt-disabled-high-bdp",
            "timestamps disabled on a high-BDP path: no PAWS protection "
            "against wrapped sequence numbers, weaker RTT estimation",
        )
    max_throughput_mbps = (
        max_window * 8 / (rtt_ms / 1000) / 1e6 if rtt_ms > 0 else float("inf")
    )
    return {
        "bdp_bytes": round(bdp),
        "required_shift": need,
        "window_scaling": scaling,
        "effective_shift": effective_shift,
        "max_window_bytes": max_window,
        "timestamps": timestamps,
        "max_throughput_mbps": round(max_throughput_mbps, 2),
        "fills_pipe": max_window >= bdp,
        "findings": findings,
    }


def main(argv: list[str]) -> int:
    args = (
        json.loads(argv[1])
        if len(argv) > 1
        else {
            "bandwidth_mbps": 1000,
            "rtt_ms": 80,
            "local_wscale": 9,
            "remote_wscale": 9,
            "local_timestamps": True,
            "remote_timestamps": True,
        }
    )
    result = evaluate(**args)
    print(json.dumps(result, indent=2))
    return 1 if any(f["severity"] == "error" for f in result["findings"]) else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
