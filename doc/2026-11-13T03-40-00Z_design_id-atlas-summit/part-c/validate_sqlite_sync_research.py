#!/usr/bin/env python3
"""Validator for the #10212 (C9135-03) single-writer SQLite sync research matrix.

Oracle (research-matrix): redb, D1, Litestream and Turso Sync each have
authority, conflict, recovery/restore, limits and evidence-source fields.
If comparable measurements are absent, the result says not measured and
contains no placement winner.

Usage:
    python3 -I validate_sqlite_sync_research.py --input sqlite-sync-research-report.json

Exit 0 when the matrix satisfies the oracle; exit 1 with one line per
violation otherwise. Generates no measurements.
"""

import argparse
import json
import sys

REQUIRED_CANDIDATES = {"redb", "D1", "Litestream", "Turso Sync"}
REQUIRED_FIELDS = (
    "authority",
    "conflict",
    "recovery_restore",
    "limits",
    "evidence_sources",
)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--input", required=True, help="path to sqlite-sync-research-report.json"
    )
    args = parser.parse_args()

    with open(args.input, encoding="utf-8") as fh:
        report = json.load(fh)

    errors = []
    candidates = report.get("candidates")
    if not isinstance(candidates, list):
        errors.append("candidates: missing or not a list")
        candidates = []

    by_name = {}
    for cand in candidates:
        if isinstance(cand, dict) and cand.get("name"):
            by_name[cand["name"]] = cand

    missing = REQUIRED_CANDIDATES - set(by_name)
    if missing:
        errors.append(f"candidates: missing {sorted(missing)}")

    for name in sorted(REQUIRED_CANDIDATES & set(by_name)):
        cand = by_name[name]
        for field in REQUIRED_FIELDS:
            value = cand.get(field)
            if field == "evidence_sources":
                if not (
                    isinstance(value, list)
                    and value
                    and all(isinstance(v, str) and v for v in value)
                ):
                    errors.append(
                        f"{name}.{field}: must be a non-empty list of source refs"
                    )
            elif not (isinstance(value, str) and value.strip()):
                errors.append(f"{name}.{field}: must be a non-empty string")

    measured = [
        c.get("name")
        for c in candidates
        if isinstance(c, dict) and c.get("measurements") != "not measured"
    ]
    if measured:
        if report.get("status") == "not measured":
            errors.append(
                f"status says not measured but candidates claim measurements: {measured}"
            )
    else:
        if report.get("status") != "not measured":
            errors.append(
                "no comparable measurements present, so status must be 'not measured'"
            )
        if report.get("placement_winner") is not None:
            errors.append(
                "no comparable measurements present, so placement_winner must be null"
            )

    if errors:
        for err in errors:
            print(f"FAIL: {err}")
        return 1
    print(
        "OK: research matrix complete for redb, D1, Litestream, Turso Sync; "
        "status=not measured; no placement winner"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
