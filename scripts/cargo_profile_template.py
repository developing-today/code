#!/usr/bin/env python3
"""Cargo workspace [profile.*] custom-inheritance template (#26502).

Separates three intents that a single [profile.release] conflates:

* ``release`` -- the shipped-code baseline (optimised, debuginfo kept
  out of the binary, overflow behaviour explicit).
* ``dist`` -- distribution artifacts: inherits ``release``, thin LTO,
  stripped symbols. Inheriting (not copying) means release fixes flow
  through; a dist profile that re-specifies opt-level silently forks.
* ``profiling`` -- inherits ``release`` so timings resemble shipped
  code, but with line-table debuginfo for profilers; inheriting
  ``dev`` would profile unoptimised code and mislead.

Validation rejects inheritance cycles, unknown inherit targets,
profiling without debuginfo, dist without strip, and any profile
that leaves ``overflow-checks`` implicit in release-derived profiles
(the shipped arithmetic semantics must be a decision, not a default).
Refs #21513.
"""

from __future__ import annotations

import sys

TEMPLATE = """\
# Cargo workspace profile template (#26502). Refs #21513.
# Place at the workspace root Cargo.toml.

[profile.release]
opt-level = 3
debug = false
overflow-checks = false
# Explicit: shipped arithmetic wraps in release unless a crate opts in.

[profile.dist]
inherits = "release"
lto = "thin"
strip = "symbols"
overflow-checks = false

[profile.profiling]
inherits = "release"
debug = "line-tables-only"
strip = false
overflow-checks = false
"""

REQUIRED = {
    "release": {"opt-level": 3},
    "dist": {"inherits": "release", "lto": "thin", "strip": "symbols"},
    "profiling": {"inherits": "release", "debug": "line-tables-only"},
}


def resolve_inheritance(profiles, name):
    """Effective settings for a profile, following `inherits`."""
    chain, seen = [], set()
    current = name
    while current is not None:
        if current in seen:
            raise ValueError(f"profile inheritance cycle at {current}")
        if current not in profiles:
            raise ValueError(f"unknown profile {current!r}")
        seen.add(current)
        chain.append(current)
        current = profiles[current].get("inherits")
    effective = {}
    for profile_name in reversed(chain):
        effective.update(profiles[profile_name])
    effective.pop("inherits", None)
    return effective


def validate(profiles):
    findings = []
    for name, required in REQUIRED.items():
        if name not in profiles:
            findings.append(
                {
                    "code": "missing-profile",
                    "profile": name,
                    "message": f"[profile.{name}] is required",
                }
            )
            continue
        for key, want in required.items():
            got = profiles[name].get(key)
            if got != want:
                findings.append(
                    {
                        "code": "wrong-setting",
                        "profile": name,
                        "key": key,
                        "message": f"profile.{name} {key} = {got!r}, "
                        f"template requires {want!r}",
                    }
                )
    for name in profiles:
        try:
            effective = resolve_inheritance(profiles, name)
        except ValueError as exc:
            findings.append(
                {"code": "inheritance", "profile": name, "message": str(exc)}
            )
            continue
        if (
            name in ("release", "dist", "profiling")
            and "overflow-checks" not in effective
        ):
            findings.append(
                {
                    "code": "implicit-overflow",
                    "profile": name,
                    "message": f"profile.{name} leaves overflow-checks "
                    "implicit; shipped semantics must be explicit",
                }
            )
    return {"findings": findings, "valid": not findings}


def template_profiles():
    """The template as data, for validation and tests."""
    return {
        "release": {"opt-level": 3, "debug": False, "overflow-checks": False},
        "dist": {
            "inherits": "release",
            "lto": "thin",
            "strip": "symbols",
            "overflow-checks": False,
        },
        "profiling": {
            "inherits": "release",
            "debug": "line-tables-only",
            "strip": False,
            "overflow-checks": False,
        },
    }


def _self_check():
    result = validate(template_profiles())
    assert result["valid"], result
    assert 'lto = "thin"' in TEMPLATE
    assert resolve_inheritance(template_profiles(), "dist")["opt-level"] == 3
    print("cargo_profile_template: self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
