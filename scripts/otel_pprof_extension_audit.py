#!/usr/bin/env python3
"""OTel Collector pprofextension loopback/zero-overhead audit (#25751).

The pprof extension exposes CPU/heap/block/mutex profiles over HTTP
with no authentication.  It must stay bound to loopback (default
localhost:1777, never 0.0.0.0 / [::]), and in steady-state
production block_profile_fraction and mutex_profile_fraction must
be 0 -- non-zero fractions add runtime overhead to every blocking
or contended operation and are a debugging setting, not a default.
An extension that is defined but never enabled, or enabled but
never defined, is also a finding: both mean the operator's intent
and the running collector disagree.
"""

from __future__ import annotations

import re

LOOPBACK_HOSTS = {"localhost", "127.0.0.1", "::1", "[::1]"}
DEFAULT_PORT = 1777
FRACTION_KEYS = ("block_profile_fraction", "mutex_profile_fraction")


class PprofAuditError(ValueError):
    pass


def split_endpoint(endpoint):
    """(host, port) for host:port, [ipv6]:port, or bare host."""
    if not isinstance(endpoint, str) or not endpoint.strip():
        raise PprofAuditError(f"endpoint {endpoint!r} is not a string")
    endpoint = endpoint.strip()
    if endpoint.startswith("["):
        end = endpoint.find("]")
        if end < 0:
            raise PprofAuditError(f"endpoint {endpoint!r}: unclosed '['")
        host, rest = endpoint[1:end], endpoint[end + 1 :]
        if rest == "":
            return host, DEFAULT_PORT
        if not rest.startswith(":") or not rest[1:].isdigit():
            raise PprofAuditError(f"endpoint {endpoint!r}: bad port")
        return host, int(rest[1:])
    if endpoint.count(":") == 1:
        host, _, port = endpoint.partition(":")
        if not port.isdigit():
            raise PprofAuditError(f"endpoint {endpoint!r}: bad port")
        return host, int(port)
    if ":" in endpoint:  # bare IPv6 without brackets/port
        return endpoint, DEFAULT_PORT
    return endpoint, DEFAULT_PORT


def _pprof_block(config):
    extensions = (config or {}).get("extensions") or {}
    for name in ("pprof", "pprofextension"):
        if name in extensions:
            return name, extensions[name] or {}
    for name, block in extensions.items():
        if str(name).startswith("pprof/"):
            return name, block or {}
    return None, None


def _enabled_extensions(config):
    service = (config or {}).get("service") or {}
    enabled = service.get("extensions") or []
    return [str(e) for e in enabled]


def audit_config(config, environment="production"):
    """Findings (stable codes) for a parsed Collector config dict."""
    findings = []
    name, block = _pprof_block(config)
    enabled = _enabled_extensions(config)
    enabled_pprof = [e for e in enabled if e == "pprof" or e.startswith("pprof/")]
    if block is None:
        if enabled_pprof:
            findings.append("pprof-enabled-not-defined")
        return findings
    if not enabled_pprof:
        findings.append("pprof-defined-not-enabled")
    endpoint = block.get("endpoint", f"localhost:{DEFAULT_PORT}")
    try:
        host, port = split_endpoint(endpoint)
    except PprofAuditError:
        findings.append("pprof-endpoint-malformed")
        host, port = None, None
    if host is not None:
        if host in ("0.0.0.0", "::", "*", ""):
            findings.append("pprof-bound-all-interfaces")
        elif host.lower() not in LOOPBACK_HOSTS:
            findings.append("pprof-not-loopback")
        if not (1 <= port <= 65535):
            findings.append("pprof-port-out-of-range")
        elif port != DEFAULT_PORT:
            findings.append("pprof-nondefault-port")
    for key in FRACTION_KEYS:
        value = block.get(key, 0)
        if isinstance(value, bool) or not isinstance(value, (int, float)):
            findings.append(f"pprof-{key}-not-a-number")
        elif not (0 <= value <= 1):
            findings.append(f"pprof-{key}-out-of-range")
        elif environment == "production" and value != 0:
            findings.append(f"pprof-{key}-nonzero-in-production")
    return findings


def audit_text(text, environment="production"):
    """Audit raw Collector YAML text without a YAML dependency.

    Extracts the pprof block's endpoint/fractions by indentation:
    keys under a `pprof:`/`pprofextension:` mapping at any depth.
    """
    findings = []
    lines = text.splitlines()
    in_block = False
    block_indent = 0
    block = {}
    enabled = []
    for line in lines:
        stripped = line.strip()
        if not stripped or stripped.startswith("#"):
            continue
        indent = len(line) - len(line.lstrip())
        m = re.match(r"(pprof(?:extension)?(?:/[\w-]+)?):\s*$", stripped)
        if m:
            in_block, block_indent = True, indent
            continue
        if in_block:
            if indent <= block_indent:
                in_block = False
            else:
                km = re.match(r"([\w_]+):\s*(\S+)\s*$", stripped)
                if km:
                    raw = km.group(2).strip("'\"")
                    try:
                        block[km.group(1)] = (
                            float(raw) if km.group(1) in FRACTION_KEYS else raw
                        )
                    except ValueError:
                        block[km.group(1)] = raw
                continue
        em = re.match(r"extensions:\s*\[(.*)\]\s*$", stripped)
        if em:
            enabled = [
                e.strip().strip("'\"") for e in em.group(1).split(",") if e.strip()
            ]
    config = {
        "extensions": {"pprof": block} if block else {},
        "service": {"extensions": enabled},
    }
    if not block and "pprof" not in text:
        return findings
    return audit_config(config, environment)


def _self_check():
    good = {
        "extensions": {
            "pprof": {
                "endpoint": "localhost:1777",
                "block_profile_fraction": 0,
                "mutex_profile_fraction": 0,
            }
        },
        "service": {"extensions": ["pprof"]},
    }
    assert audit_config(good) == []
    bad = {
        "extensions": {
            "pprof": {"endpoint": "0.0.0.0:1777", "block_profile_fraction": 0.5}
        },
        "service": {"extensions": ["pprof"]},
    }
    got = audit_config(bad)
    assert "pprof-bound-all-interfaces" in got, got
    assert "pprof-block_profile_fraction-nonzero-in-production" in got
    print("otel_pprof_extension_audit self-check ok")


if __name__ == "__main__":
    _self_check()
