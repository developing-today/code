#!/usr/bin/env python3
"""[platforms.transport] suitability declarations and pre-flight (#21549).

Pure-core slice of IDEA-0596: validate the additive app.toml transport
block (latency_class, target_tick_hz, max_comfortable_rtt_ms,
min_carrier_tier, supports_asymmetric, preferred_carriers,
degraded_carriers, degraded_warning) and produce pre-flight advisories so
REST-only agents get explicit polling-latency warnings and SSE/WS/QUIC
upgrade hints before joining real-time worlds. Manifest surfacing and
client wiring are the umbrella's remaining scope.
"""

from __future__ import annotations

LATENCY_CLASSES = ("realtime", "interactive", "relaxed", "batch")
CARRIER_TIER = {"rest": 0, "sse": 1, "ws": 2, "quic": 3}
UPGRADE_ORDER = ("sse", "ws", "quic")
FIELDS = {
    "latency_class",
    "target_tick_hz",
    "max_comfortable_rtt_ms",
    "min_carrier_tier",
    "supports_asymmetric",
    "preferred_carriers",
    "degraded_carriers",
    "degraded_warning",
}


def _carrier_list(decl, field, errors):
    value = decl.get(field, [])
    if not isinstance(value, list) or not all(isinstance(c, str) for c in value):
        errors.append(f"{field} must be a list of carrier names")
        return []
    bad = sorted(set(value) - set(CARRIER_TIER))
    if bad:
        errors.append(f"{field} has unknown carriers: {bad}")
    if len(set(value)) != len(value):
        errors.append(f"{field} has duplicates")
    return value


def validate_declaration(decl):
    """Return a list of validation errors (empty means valid)."""
    if not isinstance(decl, dict):
        return ["declaration must be a mapping"]
    errors = []
    unknown = sorted(set(decl) - FIELDS)
    if unknown:
        errors.append(f"unknown fields: {unknown}")
    latency = decl.get("latency_class")
    if latency not in LATENCY_CLASSES:
        errors.append(f"latency_class must be one of {LATENCY_CLASSES}")
    tick = decl.get("target_tick_hz")
    if (
        isinstance(tick, bool)
        or not isinstance(tick, (int, float))
        or not 0 < tick <= 240
    ):
        errors.append("target_tick_hz must be a number in (0, 240]")
    rtt = decl.get("max_comfortable_rtt_ms")
    if isinstance(rtt, bool) or not isinstance(rtt, (int, float)) or rtt <= 0:
        errors.append("max_comfortable_rtt_ms must be positive")
    tier = decl.get("min_carrier_tier")
    if isinstance(tier, bool) or not isinstance(tier, int) or not 0 <= tier <= 3:
        errors.append("min_carrier_tier must be an integer in [0, 3]")
        tier = None
    if not isinstance(decl.get("supports_asymmetric"), bool):
        errors.append("supports_asymmetric must be a boolean")
    preferred = _carrier_list(decl, "preferred_carriers", errors)
    degraded = _carrier_list(decl, "degraded_carriers", errors)
    if not preferred:
        errors.append("preferred_carriers must not be empty")
    overlap = sorted(set(preferred) & set(degraded))
    if overlap:
        errors.append(f"carriers both preferred and degraded: {overlap}")
    if degraded and not str(decl.get("degraded_warning") or "").strip():
        errors.append("degraded_warning is required when degraded_carriers is set")
    if latency == "realtime":
        if isinstance(tick, (int, float)) and not isinstance(tick, bool) and tick < 10:
            errors.append("realtime latency_class requires target_tick_hz >= 10")
        if preferred and set(preferred) == {"rest"}:
            errors.append("realtime latency_class cannot prefer only rest (polling)")
    known_preferred = [c for c in preferred if c in CARRIER_TIER]
    if tier is not None and known_preferred:
        best = max(CARRIER_TIER[c] for c in known_preferred)
        if best < tier:
            errors.append("no preferred carrier reaches min_carrier_tier")
    return errors


def preflight(decl, client_carriers, rtt_ms=None):
    """Return (ok, advisories) for a client with the given carriers."""
    errors = validate_declaration(decl)
    if errors:
        return (False, [f"invalid declaration: {e}" for e in errors])
    client = [c for c in client_carriers if c in CARRIER_TIER]
    advisories = []
    best_client = max((CARRIER_TIER[c] for c in client), default=-1)
    ok = best_client >= decl["min_carrier_tier"]
    if not ok:
        advisories.append(
            f"client carriers {sorted(client)} below min_carrier_tier "
            f"{decl['min_carrier_tier']}"
        )
    if decl["latency_class"] in ("realtime", "interactive") and set(client) == {"rest"}:
        hints = [c for c in UPGRADE_ORDER if c in decl["preferred_carriers"]]
        advisories.append(
            "polling-latency warning: REST-only client joining a "
            f"{decl['latency_class']} world; upgrade via "
            + ("/".join(h.upper() for h in hints) if hints else "SSE/WS/QUIC")
        )
    degraded_in_use = sorted(set(client) & set(decl["degraded_carriers"]))
    if degraded_in_use and not (set(client) & set(decl["preferred_carriers"])):
        advisories.append(
            f"degraded carrier in use {degraded_in_use}: {decl['degraded_warning']}"
        )
    if rtt_ms is not None and rtt_ms > decl["max_comfortable_rtt_ms"]:
        advisories.append(
            f"rtt {rtt_ms}ms exceeds max_comfortable_rtt_ms "
            f"{decl['max_comfortable_rtt_ms']}ms"
        )
    return (ok, advisories)
