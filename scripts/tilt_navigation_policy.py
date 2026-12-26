#!/usr/bin/env python3
"""Tilt-to-navigate policy core (#21844).

Pure policy for the gyroscope navigation provider: one transient
angular-rate sample shape (explicit axes, handedness, rad/s,
timestamp unit + clock origin), neutral calibration with dead zone
and bounded sampling, explicit-activation lifecycle (stop on
blur/background, denial/revocation/unavailable are named states),
and deterministic trace replay producing ordinary left/right app
actions. Raw samples stay local; only actions leave.
"""

from __future__ import annotations
import math

MAX_RATE_HZ = 60
DEFAULT_DEAD_ZONE = 0.35  # rad/s
DEFAULT_FLICK = 1.2  # rad/s


class TiltError(ValueError):
    pass


def validate_sample(sample):
    """Return a normalized sample or raise TiltError. Null axes and
    non-finite rates are unusable readings, never zeroes."""
    if not isinstance(sample, dict):
        raise TiltError("sample must be an object")
    for axis in ("x", "y", "z"):
        value = sample.get(axis)
        if (
            value is None
            or not isinstance(value, (int, float))
            or not math.isfinite(value)
        ):
            raise TiltError(f"axis {axis} unusable")
    if sample.get("unit") != "rad/s":
        raise TiltError("unit must be rad/s (angular velocity, not absolute attitude)")
    if sample.get("handedness") not in ("right", "left"):
        raise TiltError("handedness must be declared")
    ts = sample.get("timestamp_ms")
    if not isinstance(ts, (int, float)) or ts < 0:
        raise TiltError("timestamp_ms with declared clock origin required")
    if not sample.get("clock_origin"):
        raise TiltError("clock origin must be declared")
    return {
        "x": float(sample["x"]),
        "y": float(sample["y"]),
        "z": float(sample["z"]),
        "timestamp_ms": float(ts),
    }


def calibrate(samples):
    """Neutral offset = mean of resting samples; empty or unusable
    traces refuse rather than calibrating to zero."""
    if not samples:
        raise TiltError("calibration needs resting samples")
    norm = [validate_sample(s) for s in samples]
    return {axis: sum(s[axis] for s in norm) / len(norm) for axis in ("x", "y", "z")}


def replay(
    trace, neutral=None, dead_zone=DEFAULT_DEAD_ZONE, flick=DEFAULT_FLICK, rate_hz=30
):
    """Replay a trace to left/right actions. A flick is a rate past
    the flick threshold after dead-zone subtraction; consecutive
    same-direction flicks need a return inside the dead zone first
    (one action per gesture). Clock steps back break the run."""
    if rate_hz <= 0 or rate_hz > MAX_RATE_HZ:
        raise TiltError(f"sampling rate bounded to {MAX_RATE_HZ} Hz")
    neutral = neutral or {"x": 0.0, "y": 0.0, "z": 0.0}
    actions, armed, last_ts = [], True, None
    for raw in trace:
        sample = validate_sample(raw)
        if last_ts is not None and sample["timestamp_ms"] < last_ts:
            raise TiltError("clock stepped back; run broken")
        last_ts = sample["timestamp_ms"]
        rate = sample["y"] - neutral.get("y", 0.0)
        if abs(rate) <= dead_zone:
            armed = True
        elif armed and abs(rate) >= flick:
            actions.append("right" if rate > 0 else "left")
            armed = False
    return actions


def lifecycle(state, event):
    """Explicit activation only; blur/background stop; denial,
    revocation and unavailable axes are named terminal states
    until the user re-activates."""
    table = {
        ("idle", "activate"): "active",
        ("active", "blur"): "idle",
        ("active", "background"): "idle",
        ("active", "denied"): "denied",
        ("active", "revoked"): "revoked",
        ("active", "axes-unavailable"): "unavailable",
        ("denied", "activate"): "active",
        ("revoked", "activate"): "active",
        ("unavailable", "activate"): "active",
    }
    if (state, event) not in table:
        raise TiltError(f"no transition {state} --{event}-->")
    return table[(state, event)]


def _self_check():
    s = {
        "x": 0,
        "y": 1.5,
        "z": 0,
        "unit": "rad/s",
        "handedness": "right",
        "timestamp_ms": 0,
        "clock_origin": "session",
    }
    assert replay(
        [s, {**s, "y": 0, "timestamp_ms": 33}, {**s, "y": -1.5, "timestamp_ms": 66}]
    ) == ["right", "left"]
    assert lifecycle("active", "blur") == "idle"
    print("tilt_navigation_policy self-check ok")


if __name__ == "__main__":
    _self_check()
