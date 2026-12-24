#!/usr/bin/env python3
"""Typed degraded/unsupported/stale distribution guard (#9457, DST-07).

Distribution responses must say which typed state they are in --
ok, degraded, unsupported, or stale -- never invent a runtime
capability, never present stale data as fresh, and respect a
declared payload limit (oversize is refused, not truncated
silently).
"""

STATES = ("ok", "degraded", "unsupported", "stale")


def judge_response(state, payload_bytes, limit_bytes, age_s=None,
                   max_age_s=None):
    if state not in STATES:
        return "untyped", "state %r is not a typed distribution state" % (state,)
    if not isinstance(payload_bytes, int) or payload_bytes < 0:
        return "error", "payload size %r is not a size" % (payload_bytes,)
    if limit_bytes is None or limit_bytes <= 0:
        return "unbounded", "no declared payload limit"
    if payload_bytes > limit_bytes:
        return "oversize", ("payload %d exceeds limit %d; refuse, "
                            "do not truncate silently"
                            % (payload_bytes, limit_bytes))
    if state == "ok" and max_age_s is not None:
        if age_s is None:
            return "stale-unproven", "freshness claimed without an age"
        if age_s > max_age_s:
            return "stale-as-fresh", ("age %ss exceeds %ss but state "
                                      "says ok" % (age_s, max_age_s))
    return state, ""


def judge_capability(claimed, probed):
    """A capability may only be claimed when probed present."""
    if claimed and not probed:
        return "invented", "capability claimed without a probe"
    return "ok", ""


def _self_check():
    assert judge_response("ok", 10, 100, 5, 60)[0] == "ok"
    assert judge_response("degraded", 10, 100)[0] == "degraded"
    assert judge_response("fine", 10, 100)[0] == "untyped"
    assert judge_response("ok", 101, 100)[0] == "oversize"
    assert judge_response("ok", 10, None)[0] == "unbounded"
    assert judge_response("ok", 10, 100, 61, 60)[0] == "stale-as-fresh"
    assert judge_capability(True, False)[0] == "invented"
    print("distribution_degraded_guard self-check ok")


if __name__ == "__main__":
    _self_check()
