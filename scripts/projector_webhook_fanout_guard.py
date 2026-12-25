#!/usr/bin/env python3
"""Projector webhook intake/fanout guard (#9454, DST-04).

Authenticated, delivery-deduplicated priority label events fan out as a
typed field-scoped operation through the Fleet authority adapter; the
disposable projector never gains authority. Names: unauthenticated
intake, duplicate delivery fanned out, untyped operation, operation not
field-scoped, projector granted authority, echo not reconciled, fanout
without dedup key, unbounded intake.
"""


def evaluate(snap):
    f = []
    if not snap.get("intake_authenticated"):
        f.append("intake-unauthenticated")
    if snap.get("duplicate_delivery") and snap.get("fanned_out"):
        f.append("duplicate-fanned-out")
    if not snap.get("operation_typed"):
        f.append("operation-untyped")
    if not snap.get("field_scoped"):
        f.append("operation-not-field-scoped")
    if snap.get("projector_has_authority"):
        f.append("projector-authority-granted")
    if snap.get("echo_received") and not snap.get("echo_reconciled"):
        f.append("echo-unreconciled")
    if snap.get("fanned_out") and not snap.get("dedup_key"):
        f.append("fanout-without-dedup-key")
    if not snap.get("intake_bounded"):
        f.append("intake-unbounded")
    return f


def _self_check():
    ok = {
        "intake_authenticated": True,
        "operation_typed": True,
        "field_scoped": True,
        "fanned_out": True,
        "dedup_key": "d1",
        "intake_bounded": True,
        "echo_received": True,
        "echo_reconciled": True,
    }
    assert evaluate(ok) == []
    assert "duplicate-fanned-out" in evaluate(dict(ok, duplicate_delivery=True))
    print("projector_webhook_fanout_guard self-check OK")


if __name__ == "__main__":
    _self_check()
