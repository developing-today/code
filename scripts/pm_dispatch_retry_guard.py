#!/usr/bin/env python3
"""pm-dispatch 502 retry guard (#6992).

A 502 from POST /v1/sessions or /v1/tasks is ambiguous: the upstream may
have created the session/task before the gateway failed. Blind retries
duplicate work; no retries stall sync. Rules: retry only with a dedupe
key, bounded attempts with backoff, and a 502 streak past the bound is a
named upstream-down finding, never silent queueing.
"""

MAX_ATTEMPTS = 3
MIN_BACKOFF_S = 5


def evaluate(*, status, attempt, dedupe_key, backoff_s, consecutive_502):
    findings = []
    if status == 502:
        if not dedupe_key:
            findings.append(
                "retry-without-dedupe-key: ambiguous 502 on a creating POST must not be retried blind"
            )
        if attempt > MAX_ATTEMPTS:
            findings.append(
                f"retry-budget-exceeded: attempt {attempt} > {MAX_ATTEMPTS}"
            )
        if attempt > 1 and backoff_s < MIN_BACKOFF_S:
            findings.append(f"backoff-too-short: {backoff_s}s < {MIN_BACKOFF_S}s")
        if consecutive_502 >= 5:
            findings.append(
                "upstream-down: 5+ consecutive 502s; escalate, do not keep queueing silently"
            )
    elif status is None:
        findings.append(
            "no-status: transport failure recorded without a status is unclassifiable"
        )
    return findings


def _self_check():
    assert (
        evaluate(status=200, attempt=1, dedupe_key="k", backoff_s=0, consecutive_502=0)
        == []
    )
    assert evaluate(
        status=502, attempt=1, dedupe_key=None, backoff_s=0, consecutive_502=1
    )
    print("pm_dispatch_retry_guard self-check ok")


if __name__ == "__main__":
    _self_check()
