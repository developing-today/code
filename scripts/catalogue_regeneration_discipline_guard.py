#!/usr/bin/env python3
"""Guard for id catalogue regeneration discipline (code#22117, IDEA-0065).

The capability catalogue is regenerated from the host macro plus
CLIENT_CATALOG_ENTRIES whenever the registry changes: a catalogue
whose source hash differs from the current registry is stale, rows
are never duplicated, kinds are always classified, every row carries
an evidence link, and per-target support stays distinct from
unverified (unverified is never counted as supported). The catalogue
is a generated view; hand edits are not a regeneration.
"""

from __future__ import annotations

VALID_SUPPORT = ("supported", "unsupported", "unverified")


def evaluate(record: dict) -> list[str]:
    findings: list[str] = []
    if not record.get("registry_hash"):
        findings.append("registry hash not recorded")
    if record.get("catalogue_source_hash") != record.get("registry_hash"):
        findings.append("catalogue is stale: not regenerated from the current registry")
    if record.get("hand_edited"):
        findings.append("catalogue hand-edited instead of regenerated")
    rows = record.get("rows") or []
    if not rows:
        findings.append("catalogue has no rows")
    seen: set = set()
    for row in rows:
        name = row.get("name", "?")
        if name in seen:
            findings.append(f"duplicate catalogue row {name}")
        seen.add(name)
        if not row.get("kind") or row.get("kind") == "unclassified":
            findings.append(f"row {name} has unclassified kind")
        if not row.get("evidence_link"):
            findings.append(f"row {name} missing evidence link")
        for target, support in (row.get("targets") or {}).items():
            if support not in VALID_SUPPORT:
                findings.append(
                    f"row {name} target {target} support {support!r} not in {VALID_SUPPORT}"
                )
        if row.get("counts_unverified_as_supported"):
            findings.append(f"row {name} counts unverified as supported")
    return findings


def _self_check() -> None:
    good = {
        "registry_hash": "h1",
        "catalogue_source_hash": "h1",
        "rows": [
            {
                "name": "cap-a",
                "kind": "host",
                "evidence_link": "doc/x",
                "targets": {"web": "supported", "android": "unverified"},
            }
        ],
    }
    assert evaluate(good) == []
    assert evaluate({}) != []
    print("catalogue_regeneration_discipline_guard self-check OK")


if __name__ == "__main__":
    _self_check()
