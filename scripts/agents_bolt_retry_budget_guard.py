#!/usr/bin/env python3
"""Guard for agents bolt dispatch retry budget (code#28781).

Upstream pm-dispatch 502s plus OIDC token expiry produced retry
storms. Retries are budgeted: capped attempts, monotonic backoff,
token re-minted before any retry, and a 401 after re-mint stops.
"""

from __future__ import annotations

MAX_ATTEMPTS = 3


def evaluate(attempts: list[dict]) -> list[str]:
    findings: list[str] = []
    if len(attempts) > MAX_ATTEMPTS:
        findings.append("retry-budget-exceeded")
    prev_delay = None
    for i, a in enumerate(attempts):
        if i > 0:
            if not a.get("token_reminted"):
                findings.append(f"retry-without-token-remint:{i}")
            delay = a.get("delay_s")
            if delay is None:
                findings.append(f"retry-without-backoff:{i}")
            elif prev_delay is not None and delay < prev_delay:
                findings.append(f"backoff-not-monotonic:{i}")
            if delay is not None:
                prev_delay = delay
        if a.get("status") == 401 and a.get("token_reminted") and i + 1 < len(attempts):
            findings.append("continued-after-remint-401")
        if a.get("status") in (400, 403, 404, 422) and i + 1 < len(attempts):
            findings.append(f"retried-nonretryable-status:{a.get('status')}")
    if (
        attempts
        and attempts[-1].get("status") == 502
        and not attempts[-1].get("upstream_tracked")
    ):
        findings.append("terminal-502-without-upstream-track")
    return findings


def _self_check() -> None:
    ok = [
        {"status": 502},
        {"status": 502, "token_reminted": True, "delay_s": 5, "upstream_tracked": True},
    ]
    assert evaluate(ok) == []
    assert "retry-budget-exceeded" in evaluate([{"status": 502}] * 4)


if __name__ == "__main__":
    _self_check()
    print("agents_bolt_retry_budget_guard self-check ok")
