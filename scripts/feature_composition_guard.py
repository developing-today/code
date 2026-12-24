#!/usr/bin/env python3
"""ID feature-composition guard (#14056).

Bounded slice of the feature-composition plan: a cargo-feature
catalogue with named build profiles. Profiles resolve deterministically
from the catalogue, unknown features are named (never silently
dropped), the Roc composer is itself a feature, and no profile may
enable a feature outside the catalogue or leak default features the
profile did not declare.
"""
from __future__ import annotations

from dataclasses import dataclass

# feature -> features it implies
CATALOGUE: dict[str, frozenset[str]] = {
    "core": frozenset(),
    "shell": frozenset({"core"}),
    "web-shell": frozenset({"shell"}),
    "native-shell": frozenset({"shell"}),
    "roc-composer": frozenset({"core"}),
    "roc-apps": frozenset({"roc-composer"}),
    "multiplayer": frozenset({"core"}),
    "embedded": frozenset({"core"}),
}

PROFILES: dict[str, frozenset[str]] = {
    "minimal": frozenset({"core"}),
    "web": frozenset({"web-shell", "roc-apps"}),
    "native": frozenset({"native-shell", "roc-apps", "multiplayer"}),
    "embedded": frozenset({"embedded"}),
}


@dataclass(frozen=True)
class Resolution:
    profile: str
    features: frozenset[str]
    findings: tuple[str, ...]


def resolve(profile: str,
            catalogue: dict[str, frozenset[str]] = CATALOGUE,
            profiles: dict[str, frozenset[str]] = PROFILES) -> Resolution:
    if profile not in profiles:
        return Resolution(profile, frozenset(),
                          (f"unknown profile {profile!r}",))
    findings: list[str] = []
    resolved: set[str] = set()
    stack = list(profiles[profile])
    while stack:
        feature = stack.pop()
        if feature not in catalogue:
            findings.append(f"feature {feature!r} not in catalogue")
            continue
        if feature in resolved:
            continue
        resolved.add(feature)
        stack.extend(catalogue[feature])
    return Resolution(profile, frozenset(resolved), tuple(findings))


def catalogue_findings(
        catalogue: dict[str, frozenset[str]] = CATALOGUE,
        profiles: dict[str, frozenset[str]] = PROFILES) -> list[str]:
    findings: list[str] = []
    for feature, implies in catalogue.items():
        for implied in implies:
            if implied not in catalogue:
                findings.append(
                    f"{feature} implies unknown feature {implied!r}")
    for profile in profiles:
        findings.extend(resolve(profile, catalogue, profiles).findings)
    if "roc-composer" not in catalogue:
        findings.append("Roc composer must be a catalogue feature")
    return findings


def default_leak_findings(profile: str, enabled: set[str]) -> list[str]:
    """Enabled set must equal the profile resolution — no leaked defaults."""
    expected = resolve(profile).features
    findings = [f"default feature {f!r} leaked into {profile}"
                for f in sorted(enabled - expected)]
    findings += [f"profile feature {f!r} missing from {profile} build"
                 for f in sorted(expected - enabled)]
    return findings


def self_check() -> None:
    assert catalogue_findings() == []
    web = resolve("web")
    assert {"web-shell", "shell", "core", "roc-composer",
            "roc-apps"} <= web.features
    assert resolve("nope").findings
    assert default_leak_findings("minimal", {"core", "multiplayer"})


if __name__ == "__main__":
    self_check()
    print("feature_composition_guard self-check ok")
