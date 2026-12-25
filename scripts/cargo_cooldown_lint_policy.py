#!/usr/bin/env python3
"""Cargo dependency-cooldown + lint policy evaluation (#26528).

Evaluates the three adoptions named in the issue:

* ``[registry] global-min-publish-age`` cooldown in .cargo/config.toml:
  a minimum age before a freshly published crate version may be
  selected. Adopting it without a documented security-patch override
  procedure trades supply-chain safety for unpatched-vulnerability
  latency, so the override must be named.
* Migrating ``-Dwarnings`` CI flags to ``[build] warnings = "deny"``
  so local and CI builds agree; keeping both is redundant, keeping
  only the flag means local builds silently differ.
* ``[lints.cargo] unused_dependencies`` rolled out per manifest: the
  level must be warn/deny (allow is a no-op adoption), and every
  workspace manifest must carry it or be listed as an exception.

Cooldown values accept ``"7 days"``, ``"48 hours"``, ``"2 weeks"`` or a
bare integer of days. Refs #21513.
"""

from __future__ import annotations

import re
import sys

_DURATION = re.compile(r"^\s*(\d+)\s*(day|days|hour|hours|week|weeks)?\s*$")
_UNIT_DAYS = {
    None: 1,
    "day": 1,
    "days": 1,
    "hour": 1 / 24,
    "hours": 1 / 24,
    "week": 7,
    "weeks": 7,
}


def parse_cooldown_days(value):
    """Parse a global-min-publish-age value to days (float) or None."""
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        return float(value) if value >= 0 else None
    if not isinstance(value, str):
        return None
    match = _DURATION.match(value)
    if not match:
        return None
    return int(match.group(1)) * _UNIT_DAYS[match.group(2)]


def _section_value(text, section, key):
    """Read `key = value` inside [section] of a small TOML text."""
    in_section = False
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith("[") and stripped.endswith("]"):
            in_section = stripped[1:-1].strip() == section
            continue
        if in_section:
            match = re.match(rf"{re.escape(key)}\s*=\s*(.+?)\s*(?:#.*)?$", stripped)
            if match:
                return match.group(1).strip().strip('"').strip("'")
    return None


def evaluate(
    config_text="",
    ci_flags=(),
    manifests=None,
    security_override_documented=False,
    exceptions=(),
):
    findings = []
    raw_age = _section_value(config_text, "registry", "global-min-publish-age")
    if raw_age is None:
        findings.append(
            {
                "code": "no-cooldown",
                "message": "[registry] global-min-publish-age "
                "not set; no dependency cooldown",
            }
        )
    else:
        days = parse_cooldown_days(raw_age)
        if days is None:
            findings.append(
                {"code": "bad-cooldown", "message": f"unparseable cooldown {raw_age!r}"}
            )
        elif days == 0:
            findings.append(
                {"code": "zero-cooldown", "message": "cooldown of 0 disables the gate"}
            )
        elif not security_override_documented:
            findings.append(
                {
                    "code": "no-security-override",
                    "message": "cooldown adopted without a "
                    "documented security-patch "
                    "override procedure",
                }
            )
    warnings = _section_value(config_text, "build", "warnings")
    flag_deny = any(
        f in ("-Dwarnings", "-D", "--deny=warnings") or f.startswith("-Dwarnings")
        for f in ci_flags
    )
    if warnings == "deny" and flag_deny:
        findings.append(
            {
                "code": "redundant-dwarnings",
                "message": '[build] warnings = "deny" set; '
                "drop -Dwarnings from CI flags",
            }
        )
    elif warnings != "deny" and flag_deny:
        findings.append(
            {
                "code": "flag-only-dwarnings",
                "message": "-Dwarnings only in CI: local builds "
                "differ; migrate to [build] warnings",
            }
        )
    elif warnings != "deny":
        findings.append(
            {
                "code": "warnings-not-denied",
                "message": "warnings are not denied anywhere",
            }
        )
    manifests = manifests or {}
    for name, text in sorted(manifests.items()):
        if name in exceptions:
            continue
        level = _section_value(text, "lints.cargo", "unused_dependencies")
        if level is None:
            findings.append(
                {
                    "code": "missing-unused-deps-lint",
                    "manifest": name,
                    "message": f"{name} lacks [lints.cargo] unused_dependencies",
                }
            )
        elif level not in ("warn", "deny"):
            findings.append(
                {
                    "code": "noop-unused-deps-lint",
                    "manifest": name,
                    "message": f"{name} sets unused_dependencies "
                    f"= {level!r} (no-op adoption)",
                }
            )
    return {
        "findings": findings,
        "cooldown_days": parse_cooldown_days(raw_age) if raw_age is not None else None,
        "adopted": not findings,
    }


def _self_check():
    config = (
        '[registry]\nglobal-min-publish-age = "7 days"\n[build]\nwarnings = "deny"\n'
    )
    manifest = '[lints.cargo]\nunused_dependencies = "warn"\n'
    result = evaluate(
        config, manifests={"Cargo.toml": manifest}, security_override_documented=True
    )
    assert result["adopted"], result
    assert parse_cooldown_days("48 hours") == 2.0
    print("cargo_cooldown_lint_policy: self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
