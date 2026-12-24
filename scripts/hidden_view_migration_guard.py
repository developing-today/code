#!/usr/bin/env python3
"""Hidden-view migration readiness guard (code#26103).

The shared HiddenView package landed commit/reveal and all-or-nothing
table operations; battleship/bridge/codenames/hanabi still have to
migrate onto it. This guard judges a migration record per app: an app
counts as migrated only when it commits and reveals through the shared
package, salts from a real entropy source with at least 16 bytes,
projects per viewer, and never puts plaintext in a projection. A
record claiming migration while any of those fail is a finding, not a
partial pass.
"""

import json
import sys

MIN_SALT_BYTES = 16
ENTROPY_SOURCES = {"csprng", "host"}


def evaluate(apps):
    findings = []
    seen = set()
    for app in apps:
        name = app.get("name", "")
        if not name:
            findings.append("unnamed app record")
            continue
        if name in seen:
            findings.append(f"{name}: duplicate migration record")
        seen.add(name)
        migrated = bool(app.get("migrated"))
        if migrated and not app.get("uses_commit"):
            findings.append(f"{name}: migrated but does not commit via HiddenView")
        if migrated and not app.get("uses_reveal"):
            findings.append(f"{name}: migrated but does not reveal via HiddenView")
        if migrated and app.get("legacy_commitment"):
            findings.append(f"{name}: migrated but legacy commitment path remains")
        salt = app.get("salt_bytes")
        if migrated and (not isinstance(salt, int) or salt < MIN_SALT_BYTES):
            findings.append(f"{name}: salt under {MIN_SALT_BYTES} bytes")
        if migrated and app.get("salt_source") not in ENTROPY_SOURCES:
            findings.append(f"{name}: salt source is not csprng/host")
        if app.get("plaintext_in_projection"):
            findings.append(f"{name}: plaintext present in per-viewer projection")
        if migrated and not app.get("per_viewer_projection"):
            findings.append(f"{name}: no per-viewer projection")
    return findings


def _self_check():
    good = [
        {
            "name": "battleship",
            "migrated": True,
            "uses_commit": True,
            "uses_reveal": True,
            "legacy_commitment": False,
            "salt_bytes": 32,
            "salt_source": "csprng",
            "plaintext_in_projection": False,
            "per_viewer_projection": True,
        }
    ]
    assert evaluate(good) == []
    bad = [dict(good[0], salt_bytes=8)]
    assert evaluate(bad), "short salt must be a finding"
    print("hidden_view_migration_guard self-check ok")


if __name__ == "__main__":
    if "--self-check" in sys.argv:
        _self_check()
    else:
        print(json.dumps(evaluate(json.load(sys.stdin))))
