#!/usr/bin/env python3
"""id e2e nightly flake-quarantine guard (#30724).

Flaky nightly tests may be quarantined, never silently dropped: each
quarantine carries an owner and an expiry, the quarantined share stays
under a cap, expired quarantines fail the gate, and a quarantined test
is never counted as passing. Re-enabling needs fresh green evidence.
"""

from __future__ import annotations

import sys


def validate_quarantine(
    entries: list, total_tests: int, today: str, max_share: float = 0.05
) -> list[str]:
    errors: list[str] = []
    seen = set()
    for e in entries:
        name = (e.get("test") or "").strip()
        if not name:
            errors.append("quarantine entry without test name")
            continue
        if name in seen:
            errors.append(f"duplicate quarantine for {name}")
        seen.add(name)
        if not (e.get("owner") or "").strip():
            errors.append(f"quarantined {name} without owner")
        expires = (e.get("expires") or "").strip()
        if not expires:
            errors.append(f"quarantined {name} without expiry")
        elif expires < today:
            errors.append(f"quarantine for {name} expired {expires}")
        if e.get("counted_as_pass"):
            errors.append(f"quarantined {name} counted as pass")
        if e.get("re_enabled") and not e.get("green_evidence"):
            errors.append(f"{name} re-enabled without green evidence")
    if total_tests <= 0:
        errors.append("total_tests must be positive")
    elif len(entries) / total_tests > max_share:
        errors.append(
            f"quarantined {len(entries)}/{total_tests} over share cap {max_share}"
        )
    return errors


def main() -> int:
    entries = [
        {
            "test": "e2e::login",
            "owner": "felix",
            "expires": "2027-01-15",
            "counted_as_pass": False,
        }
    ]
    errs = validate_quarantine(entries, 200, "2026-12-24")
    print("id_e2e_nightly_flake_quarantine_guard self-check:", errs or "ok")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
