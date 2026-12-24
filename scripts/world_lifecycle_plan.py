#!/usr/bin/env python3
"""World tombstone and migration planner (#3899).

Pure state-machine core for world lifecycle work.  Migration is an
export/import into a new world ID, never a live move or dual-homing:
the source remains authoritative and the target remains non-serving
until import verification succeeds.  Tombstoning fences writers and
revokes access while preserving blobs that live references still need.
"""

from __future__ import annotations

import sys

MIGRATION_PHASES = (
    "export_authorized",
    "imported_unverified",
    "verified",
    "memberships_reissued",
    "discovery_switched",
    "source_tombstoned",
)


def plan_tombstone(world: dict) -> dict:
    """Idempotent tombstone plan; referenced blobs are never reclaimed."""
    if world.get("tombstoned"):
        return {"world_id": world.get("world_id"), "actions": [], "idempotent": True}
    referenced = sorted(set(world.get("referenced_blob_ids") or []))
    all_blobs = sorted(set(world.get("blob_ids") or []))
    reclaimable = [blob for blob in all_blobs if blob not in referenced]
    return {
        "world_id": world.get("world_id"),
        "idempotent": False,
        "actions": [
            "fence_writers",
            "revoke_memberships",
            "revoke_invitations",
            "remove_name_resolution",
            "retain_referenced_blobs",
            "gc_unreferenced_blobs_only",
        ],
        "retain_blob_ids": referenced,
        "reclaimable_blob_ids": reclaimable,
    }


def validate_migration(state: dict) -> list[str]:
    findings: list[str] = []
    source_id = state.get("source_world_id")
    target_id = state.get("target_world_id")
    phase = state.get("phase")
    if not source_id or not target_id:
        findings.append("source and target world IDs are required")
    elif source_id == target_id:
        findings.append("migration target must be a new world ID")
    if phase not in MIGRATION_PHASES:
        findings.append(f"phase must be one of {MIGRATION_PHASES}")
        return findings
    phase_index = MIGRATION_PHASES.index(phase)
    if state.get("source_serving") and state.get("target_serving"):
        findings.append("dual-homing is forbidden: both worlds are serving")
    if phase_index < MIGRATION_PHASES.index("verified") and state.get("target_serving"):
        findings.append("target must remain non-serving before verification")
    if phase_index < MIGRATION_PHASES.index("discovery_switched") and not state.get(
        "source_authoritative"
    ):
        findings.append("source must stay authoritative until discovery switches")
    if phase_index >= MIGRATION_PHASES.index("verified") and not state.get(
        "import_verified"
    ):
        findings.append("verified phase requires a successful import verification")
    if phase == "source_tombstoned" and not state.get("discovery_switched"):
        findings.append("source cannot tombstone before discovery switches")
    return findings


def migration_retry(state: dict, *, migration_id: str) -> dict:
    """Retry is idempotent and resumes from the recorded phase."""
    if state.get("migration_id") != migration_id:
        return {"allowed": False, "reason": "migration_id does not match"}
    findings = validate_migration(state)
    if findings:
        return {"allowed": False, "reason": "; ".join(findings)}
    phase = state["phase"]
    next_action = {
        "export_authorized": "import_as_new_world",
        "imported_unverified": "verify_import",
        "verified": "reissue_memberships_and_invitations",
        "memberships_reissued": "switch_explicit_discovery",
        "discovery_switched": "tombstone_source",
        "source_tombstoned": "none_complete",
    }[phase]
    return {
        "allowed": True,
        "idempotent": True,
        "resume_phase": phase,
        "next_action": next_action,
        "source_authoritative": phase != "source_tombstoned",
    }


def name_reuse_decision(tombstone: dict, proposed: dict) -> dict:
    """A reused name gets a fresh world, never the tombstone's authority."""
    reasons: list[str] = []
    if not tombstone.get("tombstoned"):
        reasons.append("name is not tombstoned")
    if proposed.get("world_id") == tombstone.get("world_id"):
        reasons.append("name reuse must not resurrect the old world ID")
    for field in ("memberships", "invitations", "blob_references"):
        if proposed.get(field):
            reasons.append(f"name reuse must not inherit {field}")
    return {"allowed": not reasons, "reasons": reasons}


def deletion_race_decision(
    *, live_reference_count: int, import_in_progress: bool
) -> dict:
    if live_reference_count < 0:
        raise ValueError("live_reference_count must be non-negative")
    preserve = live_reference_count > 0 or import_in_progress
    return {
        "fence_writers": True,
        "preserve_referenced_blobs": preserve,
        "reclaim_blobs_now": not preserve,
        "reason": (
            "live reference/import preserves blobs"
            if preserve
            else "no live references remain"
        ),
    }


def main() -> int:
    state = {
        "migration_id": "mig-1",
        "source_world_id": "world-old",
        "target_world_id": "world-new",
        "phase": "imported_unverified",
        "source_authoritative": True,
        "source_serving": True,
        "target_serving": False,
        "import_verified": False,
        "discovery_switched": False,
    }
    assert validate_migration(state) == []
    assert (
        migration_retry(state, migration_id="mig-1")["next_action"] == "verify_import"
    )
    assert plan_tombstone({"world_id": "w", "tombstoned": True})["actions"] == []
    print("world_lifecycle_plan self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
