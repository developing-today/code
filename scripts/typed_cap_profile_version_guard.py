#!/usr/bin/env python3
"""Profile-version guard for typed capability profiles (#26114).

Migration ratchet (KA) and alias sunset (LB) slices cover stringly
caps and aliases; this slice covers the generated profile itself:
schema version within the supported window, no unknown or duplicate
capabilities, no silent downgrade from the previously installed
profile, and every capability carrying a typed value kind.
Pure stdlib; caller supplies profile rows.
"""

from __future__ import annotations

_MIN_VERSION = 1
_MAX_VERSION = 3
_KINDS = {"bool", "int", "string", "enum", "list"}


def check_profiles(rows, known_caps=None):
    """rows: [{app,schema_version,previous_version?,caps:[{name,kind}]}]."""
    findings = []
    known = set(known_caps) if known_caps is not None else None
    for row in rows:
        app = row.get("app") or "<unnamed>"
        ver = row.get("schema_version")
        if not isinstance(ver, int) or isinstance(ver, bool):
            findings.append(f"version-unparsable:{app}")
        elif ver < _MIN_VERSION:
            findings.append(f"version-below-minimum:{app}:{ver}")
        elif ver > _MAX_VERSION:
            findings.append(f"version-above-supported:{app}:{ver}")
        prev = row.get("previous_version")
        if isinstance(ver, int) and isinstance(prev, int) and ver < prev:
            findings.append(f"profile-downgrade:{app}:{prev}->{ver}")
        seen = set()
        for cap in row.get("caps") or []:
            name = cap.get("name") or "<unnamed>"
            if name in seen:
                findings.append(f"duplicate-cap:{app}:{name}")
            seen.add(name)
            if known is not None and name not in known:
                findings.append(f"unknown-cap:{app}:{name}")
            if cap.get("kind") not in _KINDS:
                findings.append(f"untyped-cap:{app}:{name}")
        if not row.get("caps"):
            findings.append(f"empty-profile:{app}")
    return sorted(findings)


def _self_check():
    good = [
        {
            "app": "cards",
            "schema_version": 2,
            "previous_version": 1,
            "caps": [{"name": "net", "kind": "bool"}],
        }
    ]
    assert check_profiles(good, ["net"]) == []
    assert any(
        f.startswith("profile-downgrade")
        for f in check_profiles(
            [dict(good[0], schema_version=1, previous_version=2)], ["net"]
        )
    )
    print("typed_cap_profile_version_guard self-check ok")


if __name__ == "__main__":
    _self_check()
