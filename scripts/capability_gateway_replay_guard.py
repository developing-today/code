#!/usr/bin/env python3
"""Guard (#21533): sender-constrained gateway proof replay discipline."""


def validate(r):
    f = []
    if not (r.get("jti_cache") is True):
        f.append("proof jti replay cache required")
    if not (r.get("replayed_jti_refused") is True):
        f.append("replayed jti must be refused")
    if not (
        isinstance(r.get("max_clock_skew_s"), (int, float))
        and 0 < r["max_clock_skew_s"] <= 300
    ):
        f.append("clock skew bound must be <= 300s")
    if not (r.get("binds_method_uri") is True):
        f.append("proof must bind method and URI")
    if not (r.get("binds_token_hash") is True):
        f.append("proof must bind access-token hash")
    if not (r.get("role_depth") == 1):
        f.append("role binding depth must be 1")
    if not (r.get("budget_decrements") is True):
        f.append("policy budget must decrement per call")
    if not (r.get("audit_hash_chained") is True):
        f.append("audit records must be hash-chained")
    if not (r.get("fragment_logged") is False):
        f.append("fragment gateway must never log the fragment")
    return f


GOOD = {
    "jti_cache": True,
    "replayed_jti_refused": True,
    "max_clock_skew_s": 60,
    "binds_method_uri": True,
    "binds_token_hash": True,
    "role_depth": 1,
    "budget_decrements": True,
    "audit_hash_chained": True,
    "fragment_logged": False,
}

if __name__ == "__main__":
    bad = validate(GOOD)
    assert not bad, bad
    print("capability_gateway_replay_guard: self-check PASS")
