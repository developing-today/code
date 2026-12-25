#!/usr/bin/env python3
"""Laptop-agent deployed-binary freshness guard (#16088).

Routing the Python client through the deployed binary only helps
if the binary on the laptop is the one that was deployed. This
pure core names the freshness contract: the binary reports its
version, the reported version matches the deployed pin, required
capabilities are advertised before use, a stale/missing binary
fails closed with a named error instead of silently falling back
to the legacy path, and version skew is surfaced, not absorbed.
Live cutover stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class Binary:
    host: str
    reports_version: bool = True
    version_matches_pin: bool = True
    required_capabilities_advertised: bool = True
    silent_legacy_fallback: bool = False
    skew_surfaced: bool = True
    missing_binary_named_error: bool = True


def validate(items) -> list:
    f = []
    for r in items:
        p = f"{r.host}:"
        if not r.reports_version:
            f.append(
                f"{p} deployed binary does not report its version; freshness is unverifiable"
            )
        if r.reports_version and not r.version_matches_pin:
            f.append(
                f"{p} binary version does not match the deployed pin; stale binary serving traffic"
            )
        if not r.required_capabilities_advertised:
            f.append(f"{p} required capabilities not advertised before use")
        if r.silent_legacy_fallback:
            f.append(
                f"{p} silent fallback to the legacy Python path masks a broken binary route"
            )
        if not r.version_matches_pin and not r.skew_surfaced:
            f.append(f"{p} version skew absorbed silently; surface it to the operator")
        if not r.missing_binary_named_error:
            f.append(f"{p} missing binary must fail closed with a named error")
    return f


def _sound():
    return Binary("amd-6")


def _self_check():
    assert validate([_sound()]) == []
    assert validate(
        [
            Binary(
                "amd-6",
                version_matches_pin=False,
                silent_legacy_fallback=True,
                skew_surfaced=False,
            )
        ]
    )
    print("laptop_agent_binary_freshness_guard self-check OK")


if __name__ == "__main__":
    _self_check()
