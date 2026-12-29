#!/usr/bin/env python3
"""Audit Cargo profiles for explicit overflow-checks settings (#27331).

Rust defaults overflow-checks to the debug-assertions setting: on in
dev/test profiles, off in release. That means integer arithmetic panics
on overflow under `cargo test` but silently wraps in shipped binaries
unless a profile says otherwise. The divergence is sometimes intended
(release-shaped CI profiles inheriting release wrap like production),
but it must never be accidental: every shipped workspace's
[profile.release] must state overflow-checks explicitly, so a future
profile edit has to argue with the line instead of inheriting a default
nobody chose.

Scope: Cargo.toml files outside examples/, fixtures/, templates/ and
preservation/ trees (those are sample or frozen inputs, not shipped
workspaces). Profiles inheriting release (inherits = "release") are
reported so test/prod wraparound parity is visible in the output.
"""

from __future__ import annotations

import pathlib
import re
import sys

EXCLUDED_PARTS = {"examples", "fixtures", "templates", "preservation", ".git"}
SECTION_RE = re.compile(r"^\s*\[([^\]]+)\]\s*$")
KEY_RE = re.compile(r"^\s*([A-Za-z0-9_-]+)\s*=\s*(.+?)\s*$")


def parse_profiles(text: str) -> dict[str, dict[str, str]]:
    """Return {profile_name: {key: value}} for [profile.*] sections.

    Sub-tables such as [profile.test.package.blake3] are keyed by their
    full dotted name and never treated as the base profile.
    """
    profiles: dict[str, dict[str, str]] = {}
    current: str | None = None
    for line in text.splitlines():
        stripped = line.split("#", 1)[0].strip()
        match = SECTION_RE.match(stripped)
        if match:
            name = match.group(1).strip()
            current = name[len("profile.") :] if name.startswith("profile.") else None
            if current is not None:
                profiles.setdefault(current, {})
            continue
        if current is None or not stripped:
            continue
        key = KEY_RE.match(stripped)
        if key:
            profiles[current][key.group(1)] = key.group(2)
    return profiles


def audit(root: pathlib.Path) -> tuple[list[str], list[str]]:
    """Return (violations, notes) for every in-scope Cargo.toml."""
    violations: list[str] = []
    notes: list[str] = []
    for path in sorted(root.rglob("Cargo.toml")):
        rel = path.relative_to(root)
        if EXCLUDED_PARTS & set(rel.parts):
            continue
        profiles = parse_profiles(path.read_text(errors="ignore"))
        release = profiles.get("release")
        if release is not None:
            setting = release.get("overflow-checks")
            if setting is None:
                violations.append(
                    f"{rel}: [profile.release] has no explicit overflow-checks; "
                    "release arithmetic wraps by default while tests panic"
                )
            else:
                notes.append(f"{rel}: release overflow-checks = {setting}")
        for name, keys in sorted(profiles.items()):
            if keys.get("inherits", "").strip('"') == "release" and "." not in name:
                notes.append(
                    f"{rel}: [profile.{name}] inherits release "
                    "(wraparound parity with production)"
                )
    return violations, notes


def main(argv: list[str]) -> int:
    root = pathlib.Path(argv[1]) if len(argv) > 1 else pathlib.Path(".")
    violations, notes = audit(root)
    for note in notes:
        print(f"OK {note}")
    for violation in violations:
        print(f"FAIL {violation}")
    print(f"overflow-profiles: {len(notes)} notes, {len(violations)} violations")
    return 1 if violations else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
