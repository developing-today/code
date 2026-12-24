#!/usr/bin/env python3
"""Roc pin + plaza ABI negotiation core (#21990).

Pure policy: plaza_abi_version() negotiation between host and app,
binary (Postcard/CBOR) vs JSON v1 host ABI selection for
high-frequency ticks, and the rehearsal gate a Roc toolchain pin
bump must pass (wasm32 Str.to_utf8 / Str.split_on regression probes)
before the pin moves. A missing plaza_abi_version export reads as
ABI 1 (JSON only); negotiation never silently downgrades below the
app's declared minimum.
"""
from __future__ import annotations

KNOWN_ABIS = {1: "json", 2: "binary-postcard"}
PIN_PROBES = ("wasm32-str-to-utf8", "wasm32-str-split-on",
              "plaza-abi-version-export", "starter-library-build")


class AbiError(ValueError):
    pass


def negotiate(host_versions, app_versions, app_minimum=1):
    """Pick the highest ABI both sides speak, at or above the app
    minimum. Returns (version, encoding) or raises AbiError."""
    host = set(host_versions or [])
    app = set(app_versions or [1])
    if not host or not app:
        raise AbiError("both sides must declare ABI versions")
    if any(not isinstance(v, int) or v not in KNOWN_ABIS
           for v in host | app):
        raise AbiError("unknown ABI version declared")
    common = sorted(v for v in host & app if v >= app_minimum)
    if not common:
        raise AbiError("no common ABI at or above app minimum "
                       f"{app_minimum}")
    version = common[-1]
    return version, KNOWN_ABIS[version]


def tick_encoding(abi_version, ticks_per_second, threshold=30):
    """Binary ABI only pays off for high-frequency ticks; below the
    threshold JSON v1 stays the debuggable default."""
    if abi_version not in KNOWN_ABIS:
        raise AbiError("unknown ABI version")
    if ticks_per_second < 0:
        raise AbiError("tick rate cannot be negative")
    if abi_version >= 2 and ticks_per_second >= threshold:
        return "binary-postcard"
    return "json"


def pin_bump_gate(current_pin, candidate_pin, probe_results):
    """A pin bump is allowed only when every named probe passed on
    the candidate; a missing probe is a refusal, not a pass."""
    if not current_pin or not candidate_pin:
        raise AbiError("both pins must be named")
    if current_pin == candidate_pin:
        return {"allowed": False, "reason": "candidate equals current pin"}
    results = probe_results or {}
    failed = [p for p in PIN_PROBES if results.get(p) is not True]
    if failed:
        return {"allowed": False, "reason": "probes not passing",
                "failed": failed}
    return {"allowed": True, "from": current_pin, "to": candidate_pin}


def _self_check():
    assert negotiate([1, 2], [1, 2]) == (2, "binary-postcard")
    assert negotiate([1], None) == (1, "json")
    assert tick_encoding(2, 60) == "binary-postcard"
    assert tick_encoding(2, 5) == "json"
    gate = pin_bump_gate("nightly-2026-10-04", "0.1.0",
                         {p: True for p in PIN_PROBES})
    assert gate["allowed"]
    print("roc_abi_negotiation self-check ok")


if __name__ == "__main__":
    _self_check()
