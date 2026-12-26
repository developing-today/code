#!/usr/bin/env python3
"""Guard for #26105: Roc app-library extraction catalogue consumers.

Every catalogue entry needs at least one working consumer example, and
each consumer must import the extracted package itself (not a vendored
copy), pin the version the catalogue records, and not build on a
deprecated entry. Orphans and stale pins are named.
"""

import sys


def validate(record):
    findings = []
    entries = {e.get("package"): e for e in record.get("entries") or []}
    if not entries:
        findings.append("extraction catalogue is empty")
    consumed = set()
    for consumer in record.get("consumers") or []:
        pkg = consumer.get("package")
        entry = entries.get(pkg)
        if entry is None:
            findings.append(
                f"consumer {consumer.get('name')}: package {pkg} not in the catalogue"
            )
            continue
        consumed.add(pkg)
        if consumer.get("imports") != pkg:
            findings.append(
                f"consumer {consumer.get('name')}: does not "
                f"import the extracted {pkg} package "
                "(vendored copy?)"
            )
        if consumer.get("pinned_version") != entry.get("version"):
            findings.append(
                f"consumer {consumer.get('name')}: pinned "
                "version does not match the catalogue"
            )
        if entry.get("deprecated"):
            findings.append(
                f"consumer {consumer.get('name')}: builds on "
                f"deprecated catalogue entry {pkg}"
            )
    for pkg in entries:
        if pkg not in consumed:
            findings.append(f"catalogue entry {pkg} has no consumer example")
    return findings


def _good():
    return {
        "entries": [{"package": "roc-deck", "version": "1.2.0", "deprecated": False}],
        "consumers": [
            {
                "name": "poker-example",
                "package": "roc-deck",
                "imports": "roc-deck",
                "pinned_version": "1.2.0",
            }
        ],
    }


def main():
    assert validate(_good()) == []
    bad = _good()
    bad["consumers"][0]["pinned_version"] = "0.9.0"
    assert validate(bad), "stale pin must be flagged"
    print("roc_extraction_consumer_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
