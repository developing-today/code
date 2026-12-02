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


def check_deletion():
    cases = 0
    for bound, authority, reviewed, moved, access_ok in itertools.product((False, True), repeat=5):
        confirmed = bound and not moved and access_ok and (authority or reviewed)
        # Complete-looking enumeration, same token, 404 and repeated scans are
        # intentionally absent from the authority predicate.
        for visible_complete, same_token, two_scans in itertools.product((False, True), repeat=3):
            decision = "confirmed" if confirmed else "hold"
            if not authority and not reviewed:
                assert decision == "hold"
            if moved or not access_ok or not bound:
                assert decision == "hold"
            cases += 1
    return cases


def check_prefixes():
    stages = ("intent", "left_history", "right_history", "history_verified",
              "write_intent", "write_accepted", "readback", "event_durable", "checkpoint")
    checked = 0
    for crash_at in range(len(stages) + 1):
        prefix = stages[:crash_at]
        if "write_accepted" in prefix:
            assert "history_verified" in prefix and "write_intent" in prefix
        committed = "checkpoint" in prefix
        assert not committed or {"readback", "event_durable"}.issubset(prefix)
        # Unknown accepted create with no provider lookup is held, not resent.
        for lookup in (False, True):
            recovery = "reconcile" if lookup else "hold"
            assert recovery != "blind_retry"
            checked += 1
    # One-sided verified history backfill creates only the absent replica.
    for existing in ({"left"}, {"right"}):
        creates = {"left", "right"} - existing
        assert len(creates) == 1 and not creates.intersection(existing)
        assert existing | creates == {"left", "right"}
    return checked


def check_checkpoint_projection():
    bases = ["verified"] * 99 + ["old"]
    pending_outbox = list(range(99))
    provider_replays = [i for i, base in enumerate(bases) if base != "verified"]
    assert provider_replays == [99]
    assert bases[:99] == ["verified"] * 99 and bases[99] == "old"
    complete_scope = False  # item100 remains unresolved
    assert not complete_scope
    projected = set()
    for event_id in pending_outbox + pending_outbox:
        projected.add(event_id)
    assert len(projected) == 99 and bases == ["verified"] * 99 + ["old"]
    return 198


def check_artifacts(root):
    text = (root / "designs/reconciliation-acceptance-2026-12-02.md").read_text()
    for prefix, size in (("T", 26), ("FI", 22), ("P", 12), ("M", 13)):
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
    return 26 + 22 + 12 + 13


def main():
    parser = argparse.ArgumentParser(description=__doc__)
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
