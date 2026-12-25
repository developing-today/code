#!/usr/bin/env python3
"""id e2e nightly retry-mask guard (#30724).

Retries must not launder flakes into clean passes: attempts are
bounded, a pass after more than one attempt is recorded as a flake,
every case carries its seed for reproduction, and a failure that did
not exhaust its retries is named instead of silently dropped.
"""

from __future__ import annotations

import sys

MAX_RETRIES_CAP = 2


def validate_retries(cases: list) -> list[str]:
    errors: list[str] = []
    if not cases:
        errors.append("no e2e cases reported")
    for c in cases:
        name = (c.get("case") or "").strip()
        if not name:
            errors.append("e2e case without name")
            continue
        if c.get("seed") is None:
            errors.append(f"case {name} without seed")
        max_retries = c.get("max_retries")
        if max_retries is None:
            errors.append(f"case {name} without max_retries")
            continue
        if max_retries > MAX_RETRIES_CAP:
            errors.append(
                f"case {name} max_retries {max_retries} over cap {MAX_RETRIES_CAP}"
            )
        attempts = c.get("attempts")
        if not attempts or attempts < 1:
            errors.append(f"case {name} without attempts")
            continue
        if attempts > max_retries + 1:
            errors.append(f"case {name} attempts {attempts} exceed max_retries+1")
        outcome = c.get("outcome")
        if outcome == "pass" and attempts > 1 and not c.get("flake_recorded"):
            errors.append(
                f"case {name} passed on attempt {attempts} without flake record"
            )
        if outcome == "fail" and attempts < max_retries + 1:
            errors.append(
                f"case {name} failed without exhausting retries "
                f"({attempts}/{max_retries + 1} attempts)"
            )
        if outcome not in ("pass", "fail"):
            errors.append(f"case {name} outcome {outcome!r} not pass/fail")
    return errors


def main() -> int:
    cases = [
        {
            "case": "login",
            "seed": 42,
            "max_retries": 2,
            "attempts": 1,
            "outcome": "pass",
        }
    ]
    errs = validate_retries(cases)
    print("id_e2e_nightly_retry_mask_guard self-check:", errs or "ok")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
