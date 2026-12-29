#!/usr/bin/env python3
"""DeterminismProfile::StrictV1 core (#21993, IDEA-0616).

Pure profile definition and conformance checker for the isolated
StrictV1 engine pool: pinned Wasmtime settings, a module-cache salt
and runtime profile id distinct from the pooled hub profile,
upfront deterministic memory ceilings, and x86-64 vs ARM64 byte-
and fuel-equality fixture comparison. Engine construction stays
with the umbrella (id-worlds sandbox.rs).
"""

import hashlib
import math
import struct

PROFILE_ID = "strict-v1"
POOLED_PROFILE_ID = "pooled-hub-v1"
MODULE_CACHE_SALT = "id-worlds/strict-v1/module-cache"
CERTIFIED_LEVELS = frozenset({"L1", "L2", "L3", "L6"})
MAX_MEMORY_BYTES = 4 * 1024 * 1024 * 1024

# The exact engine pins StrictV1 requires; any drift is a finding,
# never silently accepted.
REQUIRED_PINS = {
    "cranelift_nan_canonicalization": True,
    "wasm_relaxed_simd": False,
    "memory_init_cow": False,
    "wasm_threads": False,
}


def profile():
    return {
        "runtime_profile_id": PROFILE_ID,
        "module_cache_salt": MODULE_CACHE_SALT,
        "pins": dict(REQUIRED_PINS),
        "certified_levels": sorted(CERTIFIED_LEVELS),
    }


def validate_config(config):
    """Findings for a proposed engine config; empty means StrictV1."""
    findings = []
    if config.get("runtime_profile_id") != PROFILE_ID:
        findings.append(
            f"runtime_profile_id must be {PROFILE_ID!r} "
            f"(distinct from {POOLED_PROFILE_ID!r})"
        )
    if config.get("module_cache_salt") != MODULE_CACHE_SALT:
        findings.append("module_cache_salt must be the StrictV1 salt")
    pins = config.get("pins") or {}
    for key, want in REQUIRED_PINS.items():
        if pins.get(key) is not want:
            findings.append(f"pin {key} must be {want}")
    for key in pins:
        if key not in REQUIRED_PINS:
            findings.append(f"unknown pin {key!r} is not certified")
    ceiling = config.get("memory_ceiling_bytes")
    if (
        not isinstance(ceiling, int)
        or isinstance(ceiling, bool)
        or not 1 <= ceiling <= MAX_MEMORY_BYTES
    ):
        findings.append(
            f"memory_ceiling_bytes must be an int in "
            f"1..{MAX_MEMORY_BYTES}, declared upfront"
        )
    levels = set(config.get("levels") or [])
    if not levels or not levels <= CERTIFIED_LEVELS:
        findings.append("levels must be a non-empty subset of L1/L2/L3/L6")
    return findings


def canonical_nan_bits(value):
    """Canonical quiet-NaN bit pattern; non-NaN passes through."""
    if isinstance(value, float) and math.isnan(value):
        return struct.unpack("<Q", struct.pack("<d", float("nan")))[0] & ~(1 << 51) | (
            1 << 51
        )
    return struct.unpack("<Q", struct.pack("<d", float(value)))[0]


def fixture_digest(output_bytes, fuel):
    if fuel < 0:
        raise ValueError("fuel must be >= 0")
    h = hashlib.sha256()
    h.update(output_bytes)
    h.update(fuel.to_bytes(8, "little"))
    return "sha256:" + h.hexdigest()


def conformance(x86, arm):
    """Compare per-architecture fixtures: identical bytes and fuel.

    Each side is {name: {"output": bytes, "fuel": int}}. Returns
    findings; a missing fixture on either side is a failure, not
    a pass.
    """
    findings = []
    for name in sorted(set(x86) | set(arm)):
        if name not in x86:
            findings.append(f"{name}: missing x86-64 fixture")
            continue
        if name not in arm:
            findings.append(f"{name}: missing ARM64 fixture")
            continue
        a, b = x86[name], arm[name]
        if a["output"] != b["output"]:
            findings.append(f"{name}: output bytes differ across arch")
        if a["fuel"] != b["fuel"]:
            findings.append(f"{name}: fuel differs x86={a['fuel']} arm={b['fuel']}")
    return findings


def main():
    cfg = {
        "runtime_profile_id": PROFILE_ID,
        "module_cache_salt": MODULE_CACHE_SALT,
        "pins": dict(REQUIRED_PINS),
        "memory_ceiling_bytes": 256 * 1024 * 1024,
        "levels": ["L1", "L2"],
    }
    assert validate_config(cfg) == []
    side = {"tick": {"output": b"\x01\x02", "fuel": 1234}}
    assert conformance(side, dict(side)) == []
    assert canonical_nan_bits(float("nan")) == canonical_nan_bits(-float("nan"))
    print("determinism profile core OK")


if __name__ == "__main__":
    main()
