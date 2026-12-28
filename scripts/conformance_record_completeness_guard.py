#!/usr/bin/env python3
"""Completeness guard for the Roc conformance record (#26124).

Freshness (JM) and witness age (KN) slices check how current rows are;
this slice checks each row is complete and unambiguous: package,
witness, compiler version, result, and timestamp all present, no
duplicate package rows, no witness naming an unknown package, and a
passing result never recorded without a witness.
Pure stdlib; caller supplies record rows + known packages.
"""

from __future__ import annotations

_REQUIRED = ("package", "witness", "compiler_version", "result", "recorded_at")
_RESULTS = {"pass", "fail", "gap"}


def check_record(rows, known_packages=None):
    """rows: [{package,witness,compiler_version,result,recorded_at}]."""
    findings = []
    seen = {}
    known = set(known_packages) if known_packages is not None else None
    for row in rows:
        pkg = row.get("package") or "<unnamed>"
        for field in _REQUIRED:
            if not row.get(field):
                findings.append(f"missing-{field}:{pkg}")
        if pkg in seen:
            findings.append(f"duplicate-row:{pkg}")
        seen[pkg] = row
        if known is not None and pkg != "<unnamed>" and pkg not in known:
            findings.append(f"unknown-package:{pkg}")
        result = row.get("result")
        if result and result not in _RESULTS:
            findings.append(f"unknown-result:{pkg}:{result}")
        if result == "pass" and not row.get("witness"):
            findings.append(f"pass-without-witness:{pkg}")
        if result == "gap" and not row.get("gap_reason"):
            findings.append(f"gap-without-reason:{pkg}")
    if known is not None:
        for pkg in sorted(known - seen.keys()):
            findings.append(f"unrecorded-package:{pkg}")
    return sorted(findings)


def _self_check():
    good = [
        {
            "package": "cards",
            "witness": "cards-consumer",
            "compiler_version": "0.1",
            "result": "pass",
            "recorded_at": "2026-12-24",
        }
    ]
    assert check_record(good, ["cards"]) == []
    assert "pass-without-witness:cards" in check_record(
        [dict(good[0], witness="")], ["cards"]
    )
    print("conformance_record_completeness_guard self-check ok")


if __name__ == "__main__":
    _self_check()
