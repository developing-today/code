#!/usr/bin/env python3
"""Finite, metadata-only design experiment; NOT the production reconciler.

CLI contract: --check is required; --help is the only other argument. argparse
rejects unknown/stray/value-bearing arguments before file reads or any work.
No network, subprocesses, writes, credentials, encryption or real provider calls.
Oracles: independent Boolean merge table, deletion predicate, permitted-prefix
invariants, and artifact IDs. These checks do not prove Rust/fsync/crypto behavior.
"""

import argparse
import itertools
import json
import re
from pathlib import Path


UNKNOWN = "unknown"
# Distinct typed values; these are labels, never credential material.
VALUES = ("absent", "null", "empty", "a", "b", UNKNOWN)
# (L==B, R==B, L==R) -> expected decision, independent declarative oracle.
MERGE_TABLE = {
    (True, True, True): "unchanged",
    (False, False, True): "converged",
    (True, False, False): "right_to_left",
    (False, True, False): "left_to_right",
    (False, False, False): "conflict",
}
SWAP = {"left_to_right": "right_to_left", "right_to_left": "left_to_right"}


def plan_field(base, left, right):
    if UNKNOWN in (base, left, right):
        return "hold"
    if left == right:
        return "unchanged" if base == left else "converged"
    if left == base:
        return "right_to_left"
    if right == base:
        return "left_to_right"
    return "conflict"


def check_merge():
    cases = 0
    for base, left, right in itertools.product(VALUES, repeat=3):
        expected = "hold" if UNKNOWN in (base, left, right) else MERGE_TABLE[
            (left == base, right == base, left == right)
        ]
        actual = plan_field(base, left, right)
        assert actual == expected, (base, left, right, expected, actual)
        assert plan_field(base, right, left) == SWAP.get(actual, actual)
        # Clocks deliberately not supplied to planner; permutations cannot pick truth.
        for clocks in ((0, 1), (1, 0), (-999, 999), (999, -999)):
            observation = {"left": left, "right": right, "clocks": clocks}
            assert plan_field(base, observation["left"], observation["right"]) == actual
            cases += 1
    assert plan_field("a", "null", "absent") == "conflict"
    assert plan_field("a", "empty", "null") == "conflict"
    assert [plan_field("a", "b", "a"), plan_field("a", "a", "b")] == [
        "left_to_right", "right_to_left"
    ]  # disjoint two-field edits
    return cases


def deletion_decision(bound, authority, reviewed, moved, access_ok, **display_evidence):
    if not bound or moved or not access_ok:
        return "hold"
    if authority:
        return "confirmed"
    return "confirmed" if reviewed else "hold"


def check_deletion():
    cases = 0
    for bound, authority, reviewed, moved, access_ok in itertools.product((False, True), repeat=5):
        expected = bound and access_ok and not moved and (authority or reviewed)
        for visible_complete, same_token, two_scans in itertools.product((False, True), repeat=3):
            actual = deletion_decision(bound, authority, reviewed, moved, access_ok,
                                      complete=visible_complete, token=same_token, scans=two_scans)
            assert (actual == "confirmed") == expected
            cases += 1
    return cases


# Small executable reducer, independent of the manually enumerated allow/block
# expectations below. Every accepted action appends a fact, never rewrites history.
NEEDS = {
    "intent": set(), "left_history": {"intent"}, "right_history": {"intent"},
    "history_verified": {"left_history", "right_history"},
    "write_intent": {"history_verified"}, "write_accepted": {"write_intent"},
    "readback": {"write_accepted"}, "event_durable": {"readback"},
    "checkpoint": {"event_durable"},
}


def reduce_action(events, action):
    if action not in NEEDS or action in events or not NEEDS[action].issubset(events):
        return events, False
    return events + (action,), True


def retry_unknown(dedup, found, final, authoritative_absence):
    if found:
        return "verify"
    if dedup:
        return "retry_same_key"
    if final and authoritative_absence:
        return "retry_same_key"
    return "hold"


def check_prefixes():
    stages = tuple(NEEDS)
    checked = 0
    for crash_at in range(len(stages) + 1):
        actual = ()
        for action in stages[:crash_at]:
            actual, accepted = reduce_action(actual, action)
            assert accepted
        assert actual == stages[:crash_at]  # independent expected durable prefix
        resumed = actual
        for action in stages[crash_at:]:
            resumed, accepted = reduce_action(resumed, action)
            assert accepted
        assert resumed == stages
        checked += 1
    # Deliberately invalid attempts: missing replica/intent/readback/durability.
    for prefix, action in (((), "write_intent"), (("intent", "left_history"), "history_verified"),
                           (("intent",), "write_accepted"), (stages[:6], "checkpoint"),
                           (stages[:7], "checkpoint"), (stages, "checkpoint")):
        after, accepted = reduce_action(prefix, action)
        assert not accepted and after == prefix
        checked += 1
    cases = ((False, False, False, False, "hold"),
             (False, False, False, True, "hold"),  # lagged negative lookup, late acceptance possible
             (False, False, True, False, "hold"),
             (False, False, True, True, "retry_same_key"),
             (True, False, False, False, "retry_same_key"),
             (False, True, False, False, "verify"))
    for dedup, found, final, authoritative_absence, expected in cases:
        assert retry_unknown(dedup, found, final, authoritative_absence) == expected
        checked += 1
    for existing, expected in (({"left"}, {"right"}), ({"right"}, {"left"})):
        assert {"left", "right"} - existing == expected
        checked += 1
    return checked


def check_checkpoint_projection():
    bases = ["old"] * 100
    ledger = []
    for item in range(99):
        events = ()
        for action in NEEDS:
            events, accepted = reduce_action(events, action)
            assert accepted
        if "checkpoint" in events:
            bases[item] = "verified"
            ledger.append(item)
    blocked, accepted = reduce_action((), "checkpoint")
    assert not accepted and blocked == ()
    assert bases == ["verified"] * 99 + ["old"]
    restart_pending = [i for i, base in enumerate(bases) if base != "verified"]
    assert restart_pending == [99]
    assert not all(base == "verified" for base in bases)  # global watermark held
    projected = set()
    for event_id in ledger + ledger:
        projected.add(event_id)
    assert projected == set(range(99)) and restart_pending == [99]
    return len(ledger) * 2


def check_artifacts(root):
    text = (root / "designs/reconciliation-acceptance-2026-12-02.md").read_text()
    for prefix, size in (("T", 38), ("FI", 22), ("P", 12), ("M", 13)):
        actual = set(re.findall(r"\| (" + prefix + r"\d{2})(?:[ /|])", text))
        expected = {f"{prefix}{i:02d}" for i in range(1, size + 1)}
        assert actual == expected, (prefix, sorted(expected - actual), sorted(actual - expected))
    schema = json.loads((root / "designs/reconciliation-event-v1.schema.json").read_text())
    assert schema["additionalProperties"] is False
    assert set(schema["required"]).issubset(schema["properties"])
    for forbidden in ("value", "password", "token", "metadata", "error", "native_ref", "canonical_path"):
        assert forbidden not in schema["properties"]
    assert schema["$defs"]["digest"]["pattern"] == "^[0-9a-f]{64}$"
    assert "comparison_refs" in schema["allOf"][0]["then"]["not"]["required"]
    return 38 + 22 + 12 + 13


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--check", action="store_true", required=True)
    parser.parse_args()  # strict parse before even resolving/reading artifacts
    root = Path(__file__).resolve().parent.parent
    result = {
        "merge_clock_cases": check_merge(),
        "deletion_visibility_cases": check_deletion(),
        "abstract_crash_prefix_cases": check_prefixes(),
        "duplicate_projection_deliveries": check_checkpoint_projection(),
        "required_artifact_ids": check_artifacts(root),
        "scope": "finite design model only; no real replay, fsync, crypto or provider tests",
    }
    print(json.dumps(result, sort_keys=True))


if __name__ == "__main__":
    main()
