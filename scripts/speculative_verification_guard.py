#!/usr/bin/env python3
"""Speculative verification stage guard for claim->dispatch loop (#21057).

Opt-in, latency-only: deterministic read-only checks may start at claim
time, bound to (commit sha, tree hash, toolchain, check set), invalidated
the moment the tree moves, and never satisfying a final gate unless rerun
against the exact final tree.
"""

from __future__ import annotations

MUTATING = {"write", "network", "deploy", "publish", "mutate"}


def binding(commit_sha, tree_hash, toolchain, check_set):
    if not commit_sha or not tree_hash or not toolchain:
        raise ValueError("binding requires commit sha, tree hash, toolchain identity")
    checks = tuple(sorted(set(check_set)))
    if not checks:
        raise ValueError("binding requires a non-empty check set")
    return (commit_sha, tree_hash, toolchain, checks)


def may_start(opt_in, checks):
    """checks: dicts name/deterministic/read_only/effects."""
    findings = []
    if not opt_in:
        findings.append("speculative verification is opt-in and not enabled")
    for c in checks:
        name = c.get("name", "?")
        if not c.get("deterministic"):
            findings.append(f"{name}: non-deterministic check cannot run speculatively")
        if not c.get("read_only"):
            findings.append(f"{name}: speculative checks must be read-only")
        bad = MUTATING & set(c.get("effects") or [])
        if bad:
            findings.append(f"{name}: mutating effects {sorted(bad)} refused")
    return (not findings), findings


def is_valid(result_binding, current_tree_hash):
    """Any tree movement invalidates a speculative result."""
    return result_binding[1] == current_tree_hash


def satisfies_final_gate(result_binding, final_tree_hash, rerun_on_final):
    if not rerun_on_final:
        return False, [
            "speculative result never satisfies a final gate without "
            "a rerun against the exact final tree"
        ]
    if result_binding[1] != final_tree_hash:
        return False, ["rerun tree does not match the final tree"]
    return True, []


def reuse_decision(result_binding, final_binding):
    """Reuse only on exact binding equality; partial matches rerun."""
    if result_binding == final_binding:
        return "reuse", []
    diffs = [
        label
        for label, a, b in zip(
            ("commit", "tree", "toolchain", "check_set"), result_binding, final_binding
        )
        if a != b
    ]
    return "rerun", [f"binding differs in {', '.join(diffs)}"]


def _self_check():
    b = binding("abc", "tree1", "rustc-1", ["lint", "unit"])
    assert is_valid(b, "tree1") and not is_valid(b, "tree2")
    assert may_start(
        True,
        [{"name": "unit", "deterministic": True, "read_only": True, "effects": []}],
    )[0]
    assert not may_start(False, [])[0]
    assert not satisfies_final_gate(b, "tree1", False)[0]
    assert satisfies_final_gate(b, "tree1", True)[0]
    print("speculative_verification_guard self-check ok")


if __name__ == "__main__":
    _self_check()
