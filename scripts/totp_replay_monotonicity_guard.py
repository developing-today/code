#!/usr/bin/env python3
"""Guard for #25176: TOTP/HOTP dynamic truncation, replay monotonicity,
and per-account rate limiting (RFC 6238 / RFC 4226).

A verifier record is checked for: the 0x7fffffff dynamic-truncation mask,
single-use time steps (accepted T strictly increasing, never <= the last
accepted T), a bounded acceptance window, a per-account attempt bound
that is actually enforced, and sane digit/period parameters.
"""

import sys

EXPECTED_MASK = 0x7FFFFFFF
MAX_WINDOW_STEPS = 2  # steps either side of current T
MAX_ATTEMPTS_PER_WINDOW = 10


def validate(record):
    findings = []
    if record.get("truncation_mask") != EXPECTED_MASK:
        findings.append(
            "dynamic truncation mask is not 0x7fffffff (sign bit not cleared)"
        )
    accepted = record.get("accepted_time_steps") or []
    if len(set(accepted)) != len(accepted):
        findings.append("same time step accepted more than once (replay)")
    if accepted != sorted(accepted):
        findings.append("accepted time steps not strictly increasing")
    last = record.get("last_accepted_t")
    new_t = record.get("candidate_t")
    if last is not None and new_t is not None and new_t <= last:
        findings.append("candidate T <= last accepted T (same-window replay)")
    window = record.get("window_steps")
    if window is None or window < 0 or window > MAX_WINDOW_STEPS:
        findings.append("acceptance window missing or wider than +/-2 steps")
    limit = record.get("max_attempts_per_account_per_window")
    if not limit or limit > MAX_ATTEMPTS_PER_WINDOW:
        findings.append("per-account rate limit missing or unbounded")
    attempts = record.get("attempts_in_window")
    if (
        limit
        and attempts is not None
        and attempts > limit
        and record.get("attempt_accepted")
    ):
        findings.append("attempt accepted past the per-account rate limit")
    if record.get("digits") not in (6, 8):
        findings.append("code digits not 6 or 8")
    if record.get("period_seconds") != 30:
        findings.append("time step period is not 30 seconds")
    return findings


def _good():
    return {
        "truncation_mask": EXPECTED_MASK,
        "accepted_time_steps": [100, 101],
        "last_accepted_t": 101,
        "candidate_t": 102,
        "window_steps": 1,
        "max_attempts_per_account_per_window": 5,
        "attempts_in_window": 2,
        "attempt_accepted": True,
        "digits": 6,
        "period_seconds": 30,
    }


def main():
    assert validate(_good()) == []
    bad = dict(_good(), candidate_t=101)
    assert validate(bad), "replay must be flagged"
    print("totp_replay_monotonicity_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
