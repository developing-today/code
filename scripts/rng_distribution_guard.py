#!/usr/bin/env python3
"""Bounded-sampling distribution guard for the shared RNG (#26099).

Stream splitting, seed entropy, and migration order were pinned by
earlier lanes; this core judges how a bounded draw is produced:
reducing a raw value modulo a bound is biased unless the effective
range is a power of two, rejection sampling needs a raw range at
least as wide as the bound, bound inclusivity must be declared, and
a float draw is half-open [0,1) -- a closed upper end can return
exactly 1.0 and break index arithmetic downstream. Pure stdlib.
"""

from __future__ import annotations

_METHODS = {"rejection", "modulo", "multiply-shift"}


def check_sampler(method, bound, semantics=None, raw_bits=32, float_range=None):
    findings = []
    if method not in _METHODS:
        findings.append(f"unknown-method:{method}")
    bound_ok = isinstance(bound, int) and not isinstance(bound, bool) and bound > 0
    if not bound_ok:
        findings.append(f"invalid-bound:{bound!r}")
    if semantics not in ("exclusive", "inclusive"):
        findings.append(f"bound-semantics-undeclared:{semantics!r}")
    if bound_ok and semantics in ("exclusive", "inclusive"):
        effective = bound + 1 if semantics == "inclusive" else bound
        if effective < 2:
            findings.append(f"degenerate-range:{effective}")
        if method == "modulo" and effective & (effective - 1) != 0:
            findings.append(f"modulo-bias:range-{effective}-not-power-of-two")
        if (
            isinstance(raw_bits, int)
            and not isinstance(raw_bits, bool)
            and raw_bits > 0
        ):
            if (1 << raw_bits) < effective:
                findings.append(f"raw-range-too-small:2^{raw_bits}<{effective}")
        else:
            findings.append(f"invalid-raw-bits:{raw_bits!r}")
    if float_range is not None and float_range != "[0,1)":
        findings.append(f"float-range-not-half-open:{float_range}")
    return sorted(set(findings))


def _self_check():
    assert (
        check_sampler("rejection", 6, semantics="exclusive", float_range="[0,1)") == []
    )
    assert check_sampler("modulo", 8, semantics="exclusive") == []
    assert any(
        f.startswith("modulo-bias")
        for f in check_sampler("modulo", 6, semantics="exclusive")
    )
    print("rng_distribution_guard self-check ok")


if __name__ == "__main__":
    _self_check()
