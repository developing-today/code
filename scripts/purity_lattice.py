#!/usr/bin/env python3
"""PurityLevel lattice core (#21992, IDEA-0615/0622).

The formal 6-level lattice L1 (pure) .. L6 (gatherer_pipeline) plus
the fail-closed ``unscoped_impure`` top, dual-vector (self, envelope)
composition, provider level-map validation, and ceiling findings.
Pure core only: mapping the 58 production providers and wiring
composition_purity.rs / ceiling_audit.rs stay with the umbrella.
"""

LEVELS = ("L1", "L2", "L3", "L4", "L5", "L6", "unscoped_impure")
_RANK = {name: rank for rank, name in enumerate(LEVELS, start=1)}
TOP = "unscoped_impure"
BOTTOM = "L1"


def parse(level):
    """Canonical level name; unknown input fails closed to the top
    only via parse_or_top — parse itself refuses, so typos in a
    provider map surface instead of silently widening a world."""
    if level not in _RANK:
        raise ValueError(f"unknown purity level {level!r}")
    return level


def parse_or_top(level):
    return level if level in _RANK else TOP


def rank(level):
    return _RANK[parse(level)]


def leq(a, b):
    """a is at most as impure as b."""
    return rank(a) <= rank(b)


def join(*levels):
    """Least upper bound: composing capabilities is as impure as the
    impurest part. Empty composition is pure (L1)."""
    if not levels:
        return BOTTOM
    return max((parse(level) for level in levels), key=rank)


def meet(*levels):
    """Greatest lower bound: the purity both sides can guarantee.
    Empty meet is the top (no guarantee offered)."""
    if not levels:
        return TOP
    return min((parse(level) for level in levels), key=rank)


def dual_vector(self_levels, envelope_levels):
    """(self_purity, envelope_purity) for a composed world: what the
    world itself does, and what its envelope permits around it."""
    return join(*self_levels), join(*envelope_levels)


def contract_findings(self_levels, envelope_levels):
    """Dual-Vector World Purity Contract: the envelope must not claim
    to be purer than the contents it wraps, and an unscoped_impure
    self can never hide inside a scoped envelope."""
    self_purity, envelope_purity = dual_vector(self_levels, envelope_levels)
    findings = []
    if rank(envelope_purity) < rank(self_purity):
        findings.append(
            f"envelope {envelope_purity} claims purer than "
            f"self {self_purity}")
    if self_purity == TOP and envelope_purity != TOP:
        findings.append("unscoped_impure self inside a scoped envelope")
    return findings


def validate_provider_map(provider_levels, required=()):
    """Findings for a provider -> minimum-level map: unknown levels,
    missing required providers, and duplicate-free coverage is the
    caller's dict invariant. Unmapped providers fail closed."""
    findings = []
    for provider in required:
        if provider not in provider_levels:
            findings.append(f"provider {provider!r} has no purity level")
    for provider, level in sorted(provider_levels.items()):
        if level not in _RANK:
            findings.append(
                f"provider {provider!r} maps to unknown level {level!r}")
    return findings


def provider_level(provider_levels, provider):
    """Minimum level for a provider; unmapped fails closed to top."""
    return parse_or_top(provider_levels.get(provider))


def ceiling_findings(named_levels, ceiling):
    """ceiling_audit slice: every named capability/world whose level
    exceeds the ceiling, in name order for stable reports."""
    parse(ceiling)
    return [
        f"{name} at {level} exceeds ceiling {ceiling}"
        for name, level in sorted(named_levels.items())
        if rank(parse_or_top(level)) > rank(ceiling)
    ]


if __name__ == "__main__":
    assert join("L1", "L4", "L2") == "L4"
    assert meet("L4", "L2") == "L2"
    assert dual_vector(["L1", "L3"], ["L5"]) == ("L3", "L5")
    assert contract_findings(["L6"], ["L2"])
    assert provider_level({}, "mystery") == TOP
    print("purity_lattice: ok")
