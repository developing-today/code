#!/usr/bin/env python3
"""OTel Collector pprofextension guardrails (#27197).

The Collector's pprof extension serves Go profiling endpoints.  In
deployment configs it must:

* bind loopback only (``localhost:1777`` by default) -- a wildcard or
  routable bind exposes heap/CPU profiles to the network;
* keep ``block_profile_fraction`` / ``mutex_profile_fraction`` at 0 in
  production unless a diagnostic window is explicitly enabled, since
  nonzero fractions add runtime overhead and contention distortion;
* actually be enabled in ``service.extensions`` when defined, so the
  config does not claim profiling that never starts (or vice versa).
"""

from __future__ import annotations

import ipaddress
import sys

LOOPBACK_HOSTS = {"localhost"}
DEFAULT_ENDPOINT = "localhost:1777"
FRACTION_KEYS = ("block_profile_fraction", "mutex_profile_fraction")


def parse_endpoint(endpoint):
    """Split an endpoint into (host, port), validating both."""
    if not isinstance(endpoint, str) or not endpoint.strip():
        raise ValueError("endpoint must be a non-empty string")
    endpoint = endpoint.strip()
    if endpoint.startswith("["):
        host, sep, port = endpoint[1:].partition("]:")
        if not sep:
            raise ValueError("endpoint {!r} is malformed".format(endpoint))
    else:
        host, sep, port = endpoint.rpartition(":")
        if not sep:
            raise ValueError(
                "endpoint {!r} must be host:port".format(endpoint)
            )
    if not host:
        raise ValueError(
            "endpoint {!r} has an empty host (wildcard bind)".format(endpoint)
        )
    try:
        port_number = int(port)
    except ValueError:
        raise ValueError("endpoint {!r} port is not an integer".format(endpoint))
    if not 1 <= port_number <= 65535:
        raise ValueError(
            "endpoint {!r} port {} out of range".format(endpoint, port_number)
        )
    return host, port_number


def _is_loopback(host):
    if host.lower() in LOOPBACK_HOSTS:
        return True
    try:
        return ipaddress.ip_address(host).is_loopback
    except ValueError:
        return False


def validate_pprof_extension(config, production=True, diagnostic_window=False):
    """Validate the pprof extension block of a Collector config."""
    findings = []
    if not isinstance(config, dict):
        return ["collector config must be a mapping"]
    extensions = config.get("extensions") or {}
    if not isinstance(extensions, dict):
        return ["collector extensions must be a mapping"]
    pprof_names = [
        name
        for name in extensions
        if name == "pprof" or name.startswith("pprof/")
    ]
    if not pprof_names:
        return findings
    service = config.get("service") or {}
    enabled = service.get("extensions") if isinstance(service, dict) else None
    enabled = enabled if isinstance(enabled, list) else []
    for name in pprof_names:
        block = extensions.get(name) or {}
        if not isinstance(block, dict):
            findings.append("extension {!r} must be a mapping".format(name))
            continue
        if name not in enabled:
            findings.append(
                "extension {!r} is defined but not listed in "
                "service.extensions; it will never start".format(name)
            )
        endpoint = block.get("endpoint", DEFAULT_ENDPOINT)
        try:
            host, _port = parse_endpoint(endpoint)
        except ValueError as exc:
            findings.append("extension {!r}: {}".format(name, exc))
        else:
            if not _is_loopback(host):
                findings.append(
                    "extension {!r} endpoint {!r} binds non-loopback "
                    "host {!r}; pprof must bind localhost/loopback "
                    "only".format(name, endpoint, host)
                )
        for key in FRACTION_KEYS:
            if key not in block:
                continue
            value = block[key]
            if isinstance(value, bool) or not isinstance(value, (int, float)):
                findings.append(
                    "extension {!r} {} {!r} must be a number".format(
                        name, key, value
                    )
                )
                continue
            if not 0 <= value <= 1:
                findings.append(
                    "extension {!r} {} {} is outside 0..1".format(
                        name, key, value
                    )
                )
            elif value != 0 and production and not diagnostic_window:
                findings.append(
                    "extension {!r} {}={} in production without an "
                    "active diagnostic window; keep it 0 by "
                    "default".format(name, key, value)
                )
    return findings


def _self_check():
    config = {
        "extensions": {"pprof": {"endpoint": "localhost:1777"}},
        "service": {"extensions": ["pprof"]},
    }
    assert validate_pprof_extension(config) == []
    bad = {
        "extensions": {"pprof": {"endpoint": "0.0.0.0:1777"}},
        "service": {"extensions": ["pprof"]},
    }
    assert validate_pprof_extension(bad)
    print("otel_pprof_extension_guard self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
