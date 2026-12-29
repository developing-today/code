#!/usr/bin/env python3
"""pm-dispatch 502 guard (#6992).

Both pm-dispatch write endpoints answered HTTP 502 for days, and the
failure-recovery path queued its follow-up through the same dead
service, so the outage was silent. This pure core pins the consumer
contract: a 502 from either endpoint is a service-down finding (not a
retryable blip after the bounded attempts), the failure follow-up
must use a channel independent of pm-dispatch, and a run whose
dispatch and follow-up both failed must surface as failed, never
green.
"""

MAX_ATTEMPTS = 3
WRITE_ENDPOINTS = ("/v1/sessions", "/v1/tasks")


def judge_attempts(statuses):
    """Judge the HTTP statuses of dispatch attempts.

    Returns (outcome, finding): outcome is "ok", "retry", or "down".
    502/503/504 count toward the bound; exhausting it is "down".
    """
    if not statuses:
        return "retry", "no attempt made yet"
    if any(s == 200 or s == 201 for s in statuses):
        return "ok", ""
    gateway = [s for s in statuses if s in (502, 503, 504)]
    if len(gateway) >= MAX_ATTEMPTS:
        return "down", (
            "pm-dispatch gateway failure x%d; service down, "
            "escalate out-of-band" % len(gateway)
        )
    if gateway:
        return "retry", "gateway failure %s; bounded retry" % (gateway,)
    return "down", "non-gateway failure statuses %r" % (statuses,)


def followup_channel_ok(channel):
    """The failure follow-up must not depend on pm-dispatch itself."""
    if not isinstance(channel, str) or not channel.strip():
        return False
    return "pm-dispatch" not in channel.lower()


def run_verdict(dispatch_outcome, followup_ok):
    """A run is green only if dispatch succeeded."""
    if dispatch_outcome == "ok":
        return "success"
    if followup_ok:
        return "failure-followup-queued"
    return "failure-silent"


def _self_check():
    assert judge_attempts([502, 502, 502])[0] == "down"
    assert judge_attempts([502])[0] == "retry"
    assert judge_attempts([502, 201])[0] == "ok"
    assert not followup_channel_ok("pm-dispatch POST /v1/tasks")
    assert followup_channel_ok("github issue")
    assert run_verdict("down", False) == "failure-silent"
    print("pm_dispatch_502_guard: self-check ok")


if __name__ == "__main__":
    _self_check()
