#!/usr/bin/env python3
"""Native Android client policy core (developing-today/code#7938).

Bounded slice: the design invariants of the thick, local-first
Android client as a decision oracle. Kotlin/Rust host wiring stays
with the umbrella slices; this module pins the rules they must meet:

- Client-only boundary: no wasmtime, web/Axum server, SSH, or
  serve/listener code in the Android dependency graph; hosting a
  world from the phone is out of scope for v1.
- Identity: Ed25519 in hardware-backed storage where proven, else
  the encrypted-key-envelope fallback; backup exclusions, biometric
  invalidation, and key zeroization are mandatory either way.
- Local journal: no remote event is shown committed before the
  authority accepts it; interruption/storage-full leaves it pending.
- Phone provider: two gates (ID grant AND Android permission),
  foreground-only actuation, revoke/suspend immediate;
  AppFunctions may be a projection, never authority.
- Presence: honest, no guaranteed background wake, no push service
  without a separate approved decision.
- Release: sideload and Play tracks share one signing lineage, or
  an explicit channel-migration decision is recorded.
"""

from __future__ import annotations

FORBIDDEN_GRAPH_MODULES = frozenset({
    "wasmtime", "axum", "web-server", "ssh", "serve", "listener",
})


def dependency_graph_findings(modules) -> tuple:
    present = sorted(set(modules) & FORBIDDEN_GRAPH_MODULES)
    return tuple(f"forbidden_module_in_android_graph:{m}" for m in present)


def identity_storage_plan(hardware_ed25519_proven: bool,
                          backup_excluded: bool = True,
                          biometric_invalidation: bool = True,
                          zeroization: bool = True) -> dict:
    findings = []
    if not backup_excluded:
        findings.append("key_material_must_be_backup_excluded")
    if not biometric_invalidation:
        findings.append("biometric_invalidation_required")
    if not zeroization:
        findings.append("key_zeroization_required")
    return {
        "storage": ("hardware-backed" if hardware_ed25519_proven
                    else "encrypted-key-envelope"),
        "findings": tuple(findings),
        "ok": not findings,
    }


def journal_event_state(authority_accepted: bool,
                        interrupted: bool = False,
                        storage_full: bool = False) -> str:
    """Committed is shown only after authority acceptance."""
    if storage_full:
        return "pending_storage_full"
    if interrupted and not authority_accepted:
        return "pending_interrupted"
    return "committed" if authority_accepted else "pending"


def provider_actuation(id_grant: bool, android_permission: bool,
                       foreground: bool, suspended: bool = False,
                       revoked: bool = False,
                       via_appfunctions_projection: bool = False) -> dict:
    """Two-gate check: ID grant AND Android permission, foreground only."""
    reasons = []
    if revoked:
        reasons.append("grant_revoked")
    if suspended:
        reasons.append("grant_suspended")
    if not id_grant:
        reasons.append("id_grant_missing")
    if not android_permission:
        reasons.append("android_permission_missing")
    if not foreground:
        reasons.append("foreground_only")
    return {
        "allowed": not reasons,
        "reasons": tuple(reasons),
        # A projection is never the authority, even when allowed.
        "authority": "id-grant+android-permission",
        "projection_only": via_appfunctions_projection,
    }


def presence_plan(push_service: bool = False,
                  push_approved: bool = False,
                  guaranteed_background_wake: bool = False) -> dict:
    findings = []
    if push_service and not push_approved:
        findings.append("push_service_requires_approved_decision")
    if guaranteed_background_wake:
        findings.append("no_guaranteed_background_wake")
    return {"findings": tuple(findings), "ok": not findings,
            "presence": "honest-best-effort"}


def release_channel_plan(sideload_lineage: str, play_lineage: str,
                         migration_decision: str = "") -> dict:
    same = bool(sideload_lineage) and sideload_lineage == play_lineage
    ok = same or bool(migration_decision.strip())
    return {
        "ok": ok,
        "findings": () if ok else
        ("signing_lineage_mismatch_without_migration_decision",),
    }


def hosting_verdict(host_world_from_phone: bool) -> dict:
    if host_world_from_phone:
        return {"allowed": False,
                "reasons": ("client_only_boundary_v1",)}
    return {"allowed": True, "reasons": ()}


def _self_check() -> None:
    assert dependency_graph_findings(["id-client", "tokio"]) == ()
    assert journal_event_state(False) == "pending"
    assert provider_actuation(True, True, True)["allowed"]
    print("android_client_policy self-check ok")


if __name__ == "__main__":
    _self_check()
