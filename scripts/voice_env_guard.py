#!/usr/bin/env python3
"""Voice Line environment guard classification (#28813).

The release workflow failed first because the guard demanded a manual
dispatch on a push event, then because the protected environment does
not exist (HTTP 404) and the error read as generic unavailability.
This pure core pins the distinctions: push and workflow_dispatch on
main are both legitimate release events; a 404 reading the environment
is a named missing-environment finding (a repo admin must create it
with protection rules -- the workflow must never implicitly create
it); auth failures are a different finding from absence.
"""

RELEASE_EVENTS = ("push", "workflow_dispatch")
ENVIRONMENTS = ("voice-line-worker-upload", "voice-line-worker-promote")


def event_ok(event, ref):
    """Only main-branch push/dispatch may touch the release environment."""
    return event in RELEASE_EVENTS and ref == "refs/heads/main"


def classify_read(status, environment):
    """Classify an environment-read HTTP status.

    Returns (outcome, finding): "ok", "missing", "auth", or "error".
    """
    if environment not in ENVIRONMENTS:
        return "error", "unknown environment %r" % (environment,)
    if status == 200:
        return "ok", ""
    if status == 404:
        return "missing", (
            "protected environment %s does not exist; a repo admin "
            "must create it with deployment-branch protection -- "
            "never let the workflow implicitly create it" % environment)
    if status in (401, 403):
        return "auth", (
            "environment read refused HTTP %d; token lacks "
            "environments read, distinct from absence" % status)
    return "error", "environment read HTTP %r" % (status,)


def release_verdict(event, ref, status, environment):
    """A release may proceed only on a legitimate event with the
    protected environment present and readable."""
    if not event_ok(event, ref):
        return "refused-event"
    outcome, _ = classify_read(status, environment)
    if outcome == "ok":
        return "proceed"
    return "blocked-" + outcome


def _self_check():
    assert event_ok("push", "refs/heads/main")
    assert event_ok("workflow_dispatch", "refs/heads/main")
    assert not event_ok("pull_request", "refs/heads/main")
    assert classify_read(404, ENVIRONMENTS[0])[0] == "missing"
    assert classify_read(403, ENVIRONMENTS[0])[0] == "auth"
    assert release_verdict("push", "refs/heads/main", 404,
                           ENVIRONMENTS[0]) == "blocked-missing"
    assert release_verdict("push", "refs/heads/main", 200,
                           ENVIRONMENTS[0]) == "proceed"
    print("voice_env_guard self-check ok")


if __name__ == "__main__":
    _self_check()
