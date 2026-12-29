#!/usr/bin/env python3
"""Capability-catalogue regeneration checks (#22117).

Regenerating the catalogue from the host macro + CLIENT_CATALOG_ENTRIES
must reject duplicate rows, unclassified kinds, and missing evidence
links, with per-target support kept distinct from unverified. This
checker runs over catalogue rows (dicts, e.g. surface-coverage.csv):
identity is (surface, name); a kind/surface outside the classified
set, an empty evidence/source link, or a support value that conflates
'unverified' with a target verdict is an error naming the row.
"""

import csv
import io

CLASSIFIED_SURFACES = frozenset(
    {
        "cli",
        "client",
        "host",
        "program",
        "stdio",
        "web",
        "android",
        "shell",
        "provider",
        "capability",
    }
)
SUPPORT_VALUES = frozenset({"supported", "unsupported", "unverified", "partial"})


def check_rows(rows, classified=CLASSIFIED_SURFACES):
    errors = []
    seen = {}
    for idx, row in enumerate(rows):
        surface = (row.get("surface") or row.get("kind") or "").strip()
        name = (row.get("name") or "").strip()
        if not name:
            errors.append(f"row {idx}: missing name")
            continue
        if surface not in classified:
            errors.append(f"row {idx} ({name}): unclassified kind/surface {surface!r}")
        key = (surface, name)
        if key in seen:
            errors.append(f"row {idx} ({name}): duplicate of row {seen[key]} for {key}")
        else:
            seen[key] = idx
        evidence = (row.get("evidence") or "").strip()
        source = (row.get("source_url") or row.get("source") or "").strip()
        if not evidence and not source:
            errors.append(f"row {idx} ({name}): missing evidence link")
        support = (row.get("support") or "").strip()
        if support and support not in SUPPORT_VALUES:
            errors.append(
                f"row {idx} ({name}): support {support!r} not one of "
                f"{sorted(SUPPORT_VALUES)} (unverified stays distinct)"
            )
    return errors


def check_csv(text, classified=CLASSIFIED_SURFACES):
    return check_rows(list(csv.DictReader(io.StringIO(text))), classified)
