#!/usr/bin/env python3
"""Guard core for #22046 (lane KU)."""

MINIMUM = {"identity.read", "storage.record", "ui.render", "lifecycle"}


def audit(app):
    f = []
    if not app.get("id"):
        f.append("missing app id")
    if not app.get("version"):
        f.append("missing version")
    caps = set(app.get("capabilities") or [])
    for c in sorted(MINIMUM - caps):
        f.append(f"missing minimum capability {c}")
    for c in sorted(caps):
        if "." not in c and c not in MINIMUM:
            f.append(f"un-namespaced capability {c}")
    if app.get("ambient_authority"):
        f.append("ambient authority forbidden")
    if app.get("capabilities") is None:
        f.append("capabilities must be declared")
    if len(app.get("capabilities") or []) != len(caps):
        f.append("duplicate capabilities")
    return f


def self_check():
    assert audit({"id": "a", "version": "1", "capabilities": sorted(MINIMUM)}) == []
    assert audit({})


if __name__ == "__main__":
    self_check()
    print("id_core_app_model_guard self-check OK")
