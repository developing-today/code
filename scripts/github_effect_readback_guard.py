#!/usr/bin/env python3
"""Effect-specific GitHub preconditions/readback guard (#9516, REL-06).

GitHub effects go through existing `fleet gh` with effect-specific
preconditions (e.g. expected head SHA) and a readback confirming the
effect landed. Names: route not fleet gh, missing SHA precondition,
precondition mismatch proceeded, no readback, readback mismatch treated
as success, close without readback, retry without idempotency key,
effect claimed on dispatch alone.
"""


def evaluate(snap):
    f = []
    if snap.get("route") != "fleet-gh":
        f.append("route-not-fleet-gh")
    if not snap.get("expected_sha"):
        f.append("sha-precondition-missing")
    if (
        snap.get("expected_sha")
        and snap.get("observed_sha")
        and snap["expected_sha"] != snap["observed_sha"]
        and snap.get("proceeded")
    ):
        f.append("precondition-mismatch-proceeded")
    if snap.get("effect_applied") and not snap.get("readback_done"):
        f.append("readback-missing")
    if (
        snap.get("readback_done")
        and not snap.get("readback_matches")
        and snap.get("reported_success")
    ):
        f.append("readback-mismatch-success")
    if snap.get("issue_closed") and not snap.get("readback_done"):
        f.append("close-without-readback")
    if snap.get("retried") and not snap.get("idempotency_key"):
        f.append("retry-without-idempotency")
    if snap.get("reported_success") and not snap.get("effect_applied"):
        f.append("success-on-dispatch-only")
    return f


def _self_check():
    ok = {
        "route": "fleet-gh",
        "expected_sha": "abc",
        "observed_sha": "abc",
        "proceeded": True,
        "effect_applied": True,
        "readback_done": True,
        "readback_matches": True,
        "reported_success": True,
        "issue_closed": True,
    }
    assert evaluate(ok) == []
    assert "readback-missing" in evaluate(
        dict(ok, readback_done=False, issue_closed=False)
    )
    print("github_effect_readback_guard self-check OK")


if __name__ == "__main__":
    _self_check()
