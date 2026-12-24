#!/usr/bin/env python3
"""Account merge guard (#13975).

Auto-provisioning means one person can legitimately hold two
accounts; Drew's identity-linking policy requires merge with
no data loss.  The merge-critical set is every object type
that is unique-per-account or limited-set: merge has nowhere
to put a duplicate unless the plan names a disposition.  The
user chooses the primary account; identity rows repoint to
it, append-only history keeps naming the old account id (it
is read through the merge record, never rewritten), tokens
re-issue under the surviving sub, and profile attributes
repoint one by one — never wholesale.  A merged account
presents exactly one binding target downstream.  Pure
decision core; provider wiring stays with the umbrella.
"""
from __future__ import annotations

from dataclasses import dataclass

CARDINALITIES = ("unique", "limited", "unlimited")


@dataclass(frozen=True)
class ObjectType:
    name: str
    cardinality: str            # unique | limited | unlimited
    disposition: str = ""       # required for unique/limited


@dataclass(frozen=True)
class MergePlan:
    primary: str                # user-chosen surviving account
    secondary: str
    objects: tuple              # ObjectType inventory
    attribute_repoints: tuple = ()   # attribute names, one by one
    history_rewritten: bool = False
    tokens_reissued: bool = False


def validate_plan(plan: MergePlan) -> list:
    findings = []
    if not plan.primary.strip() or not plan.secondary.strip():
        findings.append("merge needs both account ids")
    elif plan.primary == plan.secondary:
        findings.append("primary and secondary are the same account")
    for obj in plan.objects:
        if obj.cardinality not in CARDINALITIES:
            findings.append(
                f"{obj.name}: unknown cardinality {obj.cardinality}")
        elif obj.cardinality in ("unique", "limited") \
                and not obj.disposition.strip():
            findings.append(
                f"{obj.name} is {obj.cardinality}-per-account with "
                f"no merge disposition (merge-critical set)")
    if plan.history_rewritten:
        findings.append(
            "append-only history must not be rewritten; read it "
            "through the merge record")
    if not plan.tokens_reissued:
        findings.append(
            "tokens must re-issue under the surviving sub; old "
            "sub must not keep circulating")
    seen = set()
    for attr in plan.attribute_repoints:
        if attr in seen:
            findings.append(f"attribute {attr} repointed twice")
        seen.add(attr)
        if attr in ("*", "all"):
            findings.append(
                "attributes repoint one by one, never wholesale")
    return findings


def binding_target(plan: MergePlan, account: str) -> tuple:
    """(target or None, reason).  After merge both accounts
    resolve to exactly one binding target: the primary."""
    if account == plan.primary:
        return plan.primary, "primary account"
    if account == plan.secondary:
        return plan.primary, "merged into primary"
    return None, f"{account} is not part of this merge"


def _self_check() -> None:
    plan = MergePlan(
        primary="acct-a", secondary="acct-b",
        objects=(
            ObjectType("role_set", "unique", "union, primary wins ties"),
            ObjectType("identity_row", "unlimited"),
            ObjectType("passkey", "unlimited"),
        ),
        attribute_repoints=("picture",),
        tokens_reissued=True)
    assert validate_plan(plan) == []
    assert binding_target(plan, "acct-b")[0] == "acct-a"
    bad = MergePlan("a", "b", (ObjectType("role_set", "unique"),),
                    tokens_reissued=True)
    assert validate_plan(bad)
    print("account_merge_guard self-check ok")


if __name__ == "__main__":
    _self_check()
