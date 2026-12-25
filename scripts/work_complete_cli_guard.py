#!/usr/bin/env python3
"""Direct work complete CLI guard (#9518, REL-08).

`fleet work complete` takes explicit refs, --wait/--verify, idempotency,
and a shared structured outcome for human and JSON output. Names:
implicit ref, verify skipped, wait without bound, non-idempotent repeat,
human/JSON outcome divergence, success without evidence, ambiguous ref
accepted, recovery hint missing on failure.
"""


def evaluate(snap):
    f = []
    if not snap.get("explicit_refs"):
        f.append("refs-implicit")
    if snap.get("completed") and not snap.get("verified"):
        f.append("verify-skipped")
    if snap.get("wait") and not snap.get("wait_bound_seconds"):
        f.append("wait-unbounded")
    if snap.get("repeated") and not snap.get("idempotent"):
        f.append("repeat-not-idempotent")
    if snap.get("human_outcome") != snap.get("json_outcome"):
        f.append("outcome-divergence")
    if snap.get("reported_success") and not snap.get("evidence"):
        f.append("success-without-evidence")
    if snap.get("ambiguous_ref") and snap.get("accepted"):
        f.append("ambiguous-ref-accepted")
    if snap.get("failed") and not snap.get("recovery_hint"):
        f.append("recovery-hint-missing")
    return f


def _self_check():
    ok = {
        "explicit_refs": True,
        "completed": True,
        "verified": True,
        "wait": True,
        "wait_bound_seconds": 60,
        "human_outcome": "done",
        "json_outcome": "done",
        "reported_success": True,
        "evidence": "sha:abc",
    }
    assert evaluate(ok) == []
    assert "outcome-divergence" in evaluate(dict(ok, json_outcome="pending"))
    print("work_complete_cli_guard self-check OK")


if __name__ == "__main__":
    _self_check()
