#!/usr/bin/env python3
"""#9453 DST-03 accepted-intent write records work version, decision provenance and required operation intent through existing broker; no new table before schema gate, atomic, replay-safe."""


def evaluate(s):
    f = []
    if not s.get("work_version_recorded"):
        f.append("work-version-missing")
    if not s.get("decision_provenance_recorded"):
        f.append("decision-provenance-missing")
    if not s.get("operation_intent_required"):
        f.append("operation-intent-optional")
    if not s.get("through_existing_broker"):
        f.append("broker-bypassed")
    if not s.get("write_atomic"):
        f.append("write-not-atomic")
    if not s.get("replay_idempotent"):
        f.append("replay-not-idempotent")
    if not s.get("schema_gate_respected"):
        f.append("new-table-before-schema-gate")
    if s.get("intent_without_acceptance"):
        f.append("unaccepted-intent-written")
    return f


OK = {
    "work_version_recorded": True,
    "decision_provenance_recorded": True,
    "operation_intent_required": True,
    "through_existing_broker": True,
    "write_atomic": True,
    "replay_idempotent": True,
    "schema_gate_respected": True,
    "intent_without_acceptance": False,
}


def _self_check():
    assert evaluate(OK) == []
    assert "work-version-missing" in evaluate(dict(OK, work_version_recorded=False))
    print("accepted_intent_provenance_guard self-check OK")


if __name__ == "__main__":
    _self_check()
