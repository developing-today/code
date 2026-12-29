#!/usr/bin/env python3
"""Workspace dev-profile tuning audit (#24741).

Selective `[profile.dev.package.<hot-crate>] opt-level = 2` overrides and
platform-appropriate `split-debuginfo` are only worth adopting with measured
deltas; a negative result (no override adopted, measurements recorded) is a
valid completion. This module audits a root Cargo.toml's profile tables and
judges benchmark pairs so the decision is mechanical, not vibes:

- A wildcard `[profile.dev.package."*"]` opt-level override optimises every
  dependency and usually loses more in compile time than it wins at runtime;
  it is flagged, never silently accepted as "selective".
- `split-debuginfo` values are platform-scoped: "unpacked" is macOS-only,
  "packed" is the Linux/Windows .dwp/.pdb form, "off" keeps debuginfo inline.
- Release profiles must stay untouched by a dev-tuning change.
- Adoption needs a real gain: test-runtime or link-time improvement at or
  above the threshold with no regression beyond tolerance on the other axis.
"""

from __future__ import annotations

import tomllib

SPLIT_DEBUGINFO = {"off", "packed", "unpacked"}
# split-debuginfo forms each platform's linker actually honours.
PLATFORM_SPLIT = {
    "macos": {"off", "packed", "unpacked"},
    "linux": {"off", "packed"},
    "windows": {"off", "packed"},
}
RELEASE_PROFILES = ("release", "dist", "profiling")
ADOPT_THRESHOLD_PCT = 5.0  # minimum gain on the improved axis
REGRESSION_TOLERANCE_PCT = 2.0  # maximum loss tolerated on the other axis


def audit_profiles(cargo_toml: str) -> dict:
    """Audit profile tables in a root Cargo.toml; returns findings+inventory."""
    data = tomllib.loads(cargo_toml)
    profiles = data.get("profile", {})
    findings: list[str] = []
    dev = profiles.get("dev", {})
    packages = dev.get("package", {})
    selective = {}
    for name, cfg in sorted(packages.items()):
        if name == "*":
            findings.append(
                'wildcard [profile.dev.package."*"] override is not selective: '
                "it optimises every dependency; name hot crates explicitly"
            )
            continue
        if not isinstance(cfg, dict) or "opt-level" not in cfg:
            findings.append(f"package override {name!r} sets no opt-level")
            continue
        level = cfg["opt-level"]
        if level not in (0, 1, 2, 3, "s", "z"):
            findings.append(f"package override {name!r}: invalid opt-level {level!r}")
        else:
            selective[name] = level
    split = dev.get("split-debuginfo")
    if split is not None and split not in SPLIT_DEBUGINFO:
        findings.append(f"invalid split-debuginfo {split!r} (want off|packed|unpacked)")
    return {
        "findings": findings,
        "selective_overrides": selective,
        "split_debuginfo": split,
        "release_profiles_present": [p for p in RELEASE_PROFILES if p in profiles],
    }


def check_split_debuginfo(platform: str, value: str) -> list[str]:
    """Flag a split-debuginfo value the target platform cannot honour."""
    allowed = PLATFORM_SPLIT.get(platform)
    if allowed is None:
        return [f"unknown platform {platform!r}: split-debuginfo unverifiable"]
    if value not in SPLIT_DEBUGINFO:
        return [f"invalid split-debuginfo {value!r} (want off|packed|unpacked)"]
    if value not in allowed:
        return [
            f"split-debuginfo={value!r} not honoured on {platform} "
            f"(allowed: {sorted(allowed)}); it would be silently ignored"
        ]
    return []


def release_profiles_untouched(before_toml: str, after_toml: str) -> list[str]:
    """A dev-tuning change must not alter any release-family profile."""
    before = tomllib.loads(before_toml).get("profile", {})
    after = tomllib.loads(after_toml).get("profile", {})
    out = []
    for name in RELEASE_PROFILES:
        if before.get(name) != after.get(name):
            out.append(
                f"[profile.{name}] changed by a dev-tuning change: "
                "release profiles stay untouched"
            )
    return out


def _pct_change(baseline: float, candidate: float) -> float:
    if baseline <= 0:
        raise ValueError("baseline measurement must be positive")
    return (candidate - baseline) / baseline * 100.0


def evaluate_benchmark(baseline: dict, candidate: dict) -> dict:
    """Judge a measured pair {test_runtime_s, link_time_s} for adoption.

    Adopt only when one axis improves by >= ADOPT_THRESHOLD_PCT and the
    other regresses by no more than REGRESSION_TOLERANCE_PCT. Otherwise the
    recorded outcome is "no worthwhile gain" — a valid negative result.
    """
    deltas = {}
    for axis in ("test_runtime_s", "link_time_s"):
        if axis not in baseline or axis not in candidate:
            return {
                "adopt": False,
                "deltas_pct": {},
                "reason": f"missing {axis} measurement: cannot judge",
            }
        deltas[axis] = round(_pct_change(baseline[axis], candidate[axis]), 2)
    improved = [a for a, d in deltas.items() if d <= -ADOPT_THRESHOLD_PCT]
    regressed = [a for a, d in deltas.items() if d > REGRESSION_TOLERANCE_PCT]
    if improved and not regressed:
        return {
            "adopt": True,
            "deltas_pct": deltas,
            "reason": f"{', '.join(improved)} improved >= {ADOPT_THRESHOLD_PCT}% "
            "with no regression beyond tolerance",
        }
    if regressed:
        return {
            "adopt": False,
            "deltas_pct": deltas,
            "reason": f"{', '.join(regressed)} regressed beyond "
            f"{REGRESSION_TOLERANCE_PCT}% tolerance",
        }
    return {
        "adopt": False,
        "deltas_pct": deltas,
        "reason": "no axis improved enough: negative result, record and close",
    }


def _self_check() -> None:
    audit = audit_profiles(
        '[profile.dev.package."*"]\nopt-level = 2\n'
        "[profile.dev.package.serde]\nopt-level = 2\n"
        '[profile.dev]\nsplit-debuginfo = "packed"\n'
    )
    assert audit["selective_overrides"] == {"serde": 2}, audit
    assert any("wildcard" in f for f in audit["findings"]), audit
    assert check_split_debuginfo("linux", "unpacked")
    assert not check_split_debuginfo("macos", "unpacked")
    verdict = evaluate_benchmark(
        {"test_runtime_s": 100.0, "link_time_s": 20.0},
        {"test_runtime_s": 90.0, "link_time_s": 20.2},
    )
    assert verdict["adopt"], verdict
    print("cargo_profile_tuning_audit self-check ok")


if __name__ == "__main__":
    _self_check()
