#!/usr/bin/env python3
"""OTel cumulativetodelta + probabilisticsampler evaluation (#26556).

Stateful monotonicity-aware delta conversion and trace-ID
probabilistic sampling, with the metric-semantics risks named:
counter resets and sampling-ratio changes.
"""

import hashlib


def to_delta(points):
    """points: [(start_time, value)] cumulative. Returns deltas.

    A changed start_time or a value decrease is a counter reset:
    delta is the new value itself and the point is flagged, never
    a negative delta. First point establishes baseline (delta None)
    unless start_time is known-zero, flagged by start_time == 0.
    """
    out, prev = [], None
    for start, value in points:
        if value < 0:
            raise ValueError("cumulative value must be >= 0")
        if prev is None:
            out.append({"delta": value if start == 0 else None, "reset": False})
        elif start != prev[0] or value < prev[1]:
            out.append({"delta": value, "reset": True})
        else:
            out.append({"delta": value - prev[1], "reset": False})
        prev = (start, value)
    return out


def sampled(trace_id_hex, *, ratio):
    """Deterministic trace-ID sampling: same ID, same decision,
    at every collector. Ratio must be in (0, 1]."""
    if not 0 < ratio <= 1:
        raise ValueError("sampling ratio must be in (0, 1]")
    digest = hashlib.sha256(bytes.fromhex(trace_id_hex)).digest()
    bucket = int.from_bytes(digest[:8], "big") / 2**64
    return bucket < ratio


def config_findings(cfg):
    """Risks that must be called out before adopting either processor."""
    findings = []
    if cfg.get("cumulative_to_delta") and not cfg.get("reset_handling_documented"):
        findings.append(
            "counter resets will surface as spikes unless reset handling is documented"
        )
    ratio = cfg.get("sampling_ratio")
    if ratio is not None and cfg.get("previous_sampling_ratio") not in (None, ratio):
        findings.append(
            "sampling ratio change biases rate estimates across the change boundary"
        )
    if cfg.get("probabilistic_sampler") and cfg.get("sampling_seed") == "random":
        findings.append(
            "random seed breaks cross-collector decision consistency for one trace"
        )
    return findings
