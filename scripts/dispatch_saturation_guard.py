#!/usr/bin/env python3
"""Scheduled-dispatch saturation guard (#19567).

Dispatch launches failed fleet-wide when the opencode session list
sat at its 200 completeness cap: prompt POSTs timed out, and cleanup
could not verify no live session remained, so worktrees were
retained and the pile compounded. Separately the broker /enqueue
route answered 404 (route missing) before degrading to timeouts.
This pure core pins the distinctions: at-cap is a saturation finding
that blocks new launches until pruning; a retained worktree because
liveness is unverifiable is compounding, not caution; enqueue 404 is
route-missing, distinct from unreachable.
"""

SESSION_CAP = 200


def judge_sessions(count):
    """Returns (outcome, finding): "ok", "saturated", or "error"."""
    if not isinstance(count, int) or count < 0:
        return "error", "session count %r is not a count" % (count,)
    if count >= SESSION_CAP:
        return "saturated", (
            "opencode session list at %d cap; prompt calls time out "
            "and cleanup cannot verify liveness -- prune before "
            "launching more" % SESSION_CAP
        )
    return "ok", ""


def judge_enqueue(status):
    """Classify a broker /enqueue outcome."""
    if status in (200, 201, 202):
        return "ok", ""
    if status == 404:
        return "route-missing", (
            "broker /enqueue HTTP 404: route missing on the deployed "
            "broker, not a transient failure"
        )
    if status is None:
        return "unreachable", "broker /enqueue timed out"
    return "error", "broker /enqueue HTTP %r" % (status,)


def retention_verdict(liveness_verifiable, retained):
    """Retaining a worktree whose liveness cannot be verified feeds
    the saturation that made it unverifiable."""
    if retained and not liveness_verifiable:
        return "compounding"
    if retained:
        return "retained-live"
    return "cleaned"


def _self_check():
    assert judge_sessions(200)[0] == "saturated"
    assert judge_sessions(199)[0] == "ok"
    assert judge_enqueue(404)[0] == "route-missing"
    assert judge_enqueue(None)[0] == "unreachable"
    assert retention_verdict(False, True) == "compounding"
    print("dispatch_saturation_guard self-check ok")


if __name__ == "__main__":
    _self_check()
