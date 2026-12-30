#!/usr/bin/env python3
"""Metadata schema evolution guard (developing-today/code#9095).

Doctrine: version always carried; readers accept every prior version
indefinitely; additive-only by default (add fields, add enum values
where allowed; never remove a field, never optional->required);
breaking changes parked then batched; old metadata stays valid.
"""

from __future__ import annotations


def audit_object(obj: dict) -> list[str]:
    findings = []
    if obj.get("schema_version") is None:
        findings.append("every Metadata object carries its schema version")
    return findings


def audit_evolution(old: dict, new: dict) -> list[str]:
    """old/new: {version, fields:{name:{required}}, enums:{name:{values,open}}}"""
    findings = []
    if (new.get("version") or 0) <= (old.get("version") or 0):
        findings.append("new schema version must exceed the old")
    old_f, new_f = old.get("fields") or {}, new.get("fields") or {}
    for name in old_f:
        if name not in new_f:
            findings.append(f"field {name!r} removed: additive-only, never remove")
        elif not old_f[name].get("required") and new_f[name].get("required"):
            findings.append(
                f"field {name!r} optional->required is breaking: park it, then batch"
            )
    for name, enum in (old.get("enums") or {}).items():
        new_enum = (new.get("enums") or {}).get(name)
        if new_enum is None:
            findings.append(f"enum {name!r} removed")
            continue
        removed = set(enum.get("values") or []) - set(new_enum.get("values") or [])
        if removed:
            findings.append(f"enum {name!r} values removed: {sorted(removed)}")
        added = set(new_enum.get("values") or []) - set(enum.get("values") or [])
        if added and not enum.get("open"):
            findings.append(
                f"enum {name!r} is strict/closed; adding {sorted(added)} is breaking: park it"
            )
    return findings


def reader_accepts(reader_versions: set, obj_version) -> bool:
    return obj_version in reader_versions


def audit_parking_lot(lot: dict) -> list[str]:
    findings = []
    if not lot.get("location"):
        findings.append("breaking changes go to a single named parking lot")
    for item in lot.get("items") or []:
        if not item.get("migration"):
            findings.append(
                f"parked breaking change {item.get('name')!r} needs a migration story"
            )
    if lot.get("dual_schema_support"):
        findings.append(
            "no dual-schema support burden: readers accept prior versions instead"
        )
    return findings


def _self_check() -> None:
    old = {
        "version": 1,
        "fields": {"a": {}},
        "enums": {"k": {"values": ["x"], "open": True}},
    }
    new = {
        "version": 2,
        "fields": {"a": {}, "b": {}},
        "enums": {"k": {"values": ["x", "y"], "open": True}},
    }
    assert audit_evolution(old, new) == []
    assert audit_evolution(old, {"version": 2, "fields": {}})
    assert reader_accepts({1, 2}, 1)
    print("metadata_schema_evolution_guard self-check OK")


if __name__ == "__main__":
    _self_check()
