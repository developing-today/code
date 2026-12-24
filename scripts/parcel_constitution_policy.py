#!/usr/bin/env python3
"""Parcel capability domains + world constitution core (#21495).

Pure policy for per-parcel delegated writer sets (no platform-
tokenized land) and a parameterizable world-constitution template:
parcel write authority only ever attenuates when delegated, host-
operator emergency powers are bounded and expiring and never
become community moderation, moderation actions are appealable,
pre-approval queues are opt-in per parcel, and charter amendments
need a supermajority plus a delay before they take effect.
"""

from __future__ import annotations

MAX_DELEGATION_DEPTH = 4
MAX_EMERGENCY_SECONDS = 7 * 24 * 3600
AMENDMENT_THRESHOLD = 2 / 3
AMENDMENT_DELAY_SECONDS = 24 * 3600
OPERATOR_POWERS = {"pause_world", "evict_abusive_node", "snapshot"}
MODERATION_POWERS = {"remove_content", "mute_member", "close_parcel"}


class ConstitutionError(ValueError):
    pass


def delegate(parcel, grantor_rights, grantee, rights, depth):
    """Delegate a subset of the grantor's parcel rights.

    Rights only attenuate: a delegate can never receive a right the
    grantor does not hold, and delegation chains are depth-bounded.
    """
    if depth > MAX_DELEGATION_DEPTH:
        raise ConstitutionError("delegation chain too deep")
    if not rights or not set(rights) <= set(grantor_rights):
        raise ConstitutionError("delegation must attenuate grantor rights")
    if grantee == parcel.get("owner"):
        raise ConstitutionError("owner needs no delegation")
    return {
        "parcel": parcel["id"],
        "grantee": grantee,
        "rights": sorted(rights),
        "depth": depth,
        "tokenized": False,
    }


def emergency_action(power, actor_role, issued_at, expires_at):
    """Host-operator emergency powers: bounded, expiring, and never
    a substitute for community moderation."""
    if power in MODERATION_POWERS:
        raise ConstitutionError(
            "moderation is a community power, not an operator power"
        )
    if power not in OPERATOR_POWERS:
        raise ConstitutionError(f"unknown emergency power {power!r}")
    if actor_role != "host_operator":
        raise ConstitutionError("emergency powers are operator-only")
    if expires_at <= issued_at or expires_at - issued_at > MAX_EMERGENCY_SECONDS:
        raise ConstitutionError("emergency action must expire within 7d")
    return {
        "power": power,
        "expires_at": expires_at,
        "appealable": True,
        "becomes_permanent": False,
    }


def moderate(power, actor_role, parcel, appeal_window_seconds):
    if power not in MODERATION_POWERS:
        raise ConstitutionError(f"unknown moderation power {power!r}")
    if actor_role == "host_operator":
        raise ConstitutionError("operator may not moderate; community process required")
    if appeal_window_seconds <= 0:
        raise ConstitutionError("moderation must carry an appeal window")
    return {
        "power": power,
        "parcel": parcel["id"],
        "appeal_window_seconds": appeal_window_seconds,
        "pre_approval": bool(parcel.get("pre_approval_opt_in")),
    }


def amend(charter, votes_for, votes_total, proposed_at, now):
    """Charter amendment: supermajority, then a delay, then effect.
    The charter in force governs until the delay elapses."""
    if votes_total <= 0 or votes_for / votes_total < AMENDMENT_THRESHOLD:
        raise ConstitutionError("amendment needs a two-thirds majority")
    effective_at = proposed_at + AMENDMENT_DELAY_SECONDS
    return {
        "adopted": now >= effective_at,
        "effective_at": effective_at,
        "governing": "new" if now >= effective_at else charter["id"],
    }


def self_check():
    parcel = {"id": "p1", "owner": "ada"}
    grant = delegate(parcel, {"write", "invite"}, "bo", {"write"}, 1)
    assert grant["rights"] == ["write"] and not grant["tokenized"]
    try:
        emergency_action("remove_content", "host_operator", 0, 60)
    except ConstitutionError:
        pass
    else:
        raise AssertionError("operator moderation admitted")
    assert amend({"id": "c1"}, 2, 3, 0, 10)["governing"] == "c1"
    print("parcel_constitution_policy self-check ok")


if __name__ == "__main__":
    self_check()
