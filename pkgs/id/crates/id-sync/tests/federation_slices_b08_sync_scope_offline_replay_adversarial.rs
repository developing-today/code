//! Defensive offline-replay verification tests for
//! `id_sync::federation::slices::b08_sync_scope`
//! (Refs #10209, Refs #9106).
//!
//! Exercises strict exclusion precedence and blank-config fail-closed checks,
//! exact retention-window and `expires_at` boundaries, cross-tenant /
//! cross-scope tombstone isolation, `ContentMismatch` fork detection,
//! deterministic capacity allocation and tombstone exemption, duplicate-ID
//! first-occurrence determinism, and B31 peer-policy gate enforcement.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::federation::slices::b08_sync_scope::{
    Crossing, Divergence, DivergenceKind, Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig,
    Withhold, crossing, exclusion, plan_exchange, within_capacity,
};
use id_sync::federation::slices::b31_peer_classes::{
    DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy,
};

fn full_trust_policy(scope: &str, expires_at: Option<u64>) -> PeerPolicy {
    PeerPolicy {
        peer_id: "peer-internal-1".to_owned(),
        class: PeerClass::FullyTrusted,
        operations: BTreeSet::from([Operation::SendData, Operation::AcceptData]),
        relay_granted: false,
        scope: scope.to_owned(),
        policy_version: 1,
        valid_from: Some(0),
        expires_at,
    }
}

#[test]
fn exclusion_enforces_blank_config_fail_closed_and_strict_precedence() {
    let rec = ScopedRecord::live("r1", "scope-a", "tenant-1", "dig-1", 10);

    let blank_scope = SyncScopeConfig::new("   ", "tenant-1");
    assert_eq!(
        exclusion(&rec, ObjectKind::Content, &blank_scope, 20),
        Some(Exclusion::OutsideScope)
    );

    let blank_tenant = SyncScopeConfig::new("scope-a", " ");
    assert_eq!(
        exclusion(&rec, ObjectKind::Content, &blank_tenant, 20),
        Some(Exclusion::TenantBoundary)
    );

    // Violate scope, tenant, authorization, deletion, and retention all at once.
    let cfg = SyncScopeConfig::new("scope-a", "tenant-1").with_retention(10);
    let mut multi = ScopedRecord::tombstone("r-multi", "scope-wrong", "tenant-wrong", 0);
    multi.authorized = false;

    // 1. OutsideScope wins first.
    assert_eq!(
        exclusion(&multi, ObjectKind::Content, &cfg, 50),
        Some(Exclusion::OutsideScope)
    );
    // 2. Fix scope -> TenantBoundary wins next.
    multi.scope = "scope-a".to_owned();
    assert_eq!(
        exclusion(&multi, ObjectKind::Content, &cfg, 50),
        Some(Exclusion::TenantBoundary)
    );
    // 3. Fix tenant -> NotAuthorized wins next.
    multi.trust_domain = "tenant-1".to_owned();
    assert_eq!(
        exclusion(&multi, ObjectKind::Content, &cfg, 50),
        Some(Exclusion::NotAuthorized)
    );
    // 4. Fix authorization -> DeletedByPolicy for Content, but ExpiredRetention for Tombstone.
    multi.authorized = true;
    assert_eq!(
        exclusion(&multi, ObjectKind::Content, &cfg, 50),
        Some(Exclusion::DeletedByPolicy)
    );
    assert_eq!(
        exclusion(&multi, ObjectKind::Tombstone, &cfg, 50),
        Some(Exclusion::ExpiredRetention)
    );
    // 5. Within retention window -> Tombstone allowed, Content still DeletedByPolicy.
    assert_eq!(exclusion(&multi, ObjectKind::Tombstone, &cfg, 5), None);
    assert_eq!(
        exclusion(&multi, ObjectKind::Content, &cfg, 5),
        Some(Exclusion::DeletedByPolicy)
    );
}

#[test]
fn retention_window_and_record_expires_at_enforce_exact_boundaries() {
    let cfg = SyncScopeConfig::new("scope-a", "tenant-1").with_retention(50);
    let mut rec = ScopedRecord::live("r1", "scope-a", "tenant-1", "dig-1", 100);

    // Retention window: now - admitted_at < 50 is retained; >= 50 is expired.
    assert!(!cfg.expired(&rec, 149));
    assert!(cfg.expired(&rec, 150));

    // Per-record expires_at takes effect even inside the retention window.
    rec.expires_at = Some(120);
    assert!(!cfg.expired(&rec, 119));
    assert!(cfg.expired(&rec, 120));
}

#[test]
fn remote_tombstone_cannot_retire_local_record_in_another_tenant_or_scope() {
    let cfg = SyncScopeConfig::new("scope-a", "tenant-1");
    let policy = full_trust_policy("scope-a", None);
    let gate = GateEvidence::all_pass();

    // Local holds live record under tenant-2; remote holds a tombstone for the same id in tenant-1.
    let local = vec![ScopedRecord::live(
        "shared-id",
        "scope-a",
        "tenant-2",
        "dig-local",
        10,
    )];
    let remote = vec![ScopedRecord::tombstone(
        "shared-id",
        "scope-a",
        "tenant-1",
        15,
    )];

    let plan = plan_exchange(&cfg, &local, &remote, Some(&policy), &gate, 20);
    assert!(plan.retire_local.is_empty());
    assert!(plan.pull_tombstones.is_empty());
    assert!(plan.converged());
    assert_eq!(
        plan.divergence,
        vec![Divergence {
            record_id: "shared-id".to_owned(),
            kind: DivergenceKind::TenantBoundary,
        }]
    );

    // When local record IS in scope-a/tenant-1, remote tombstone retires local content.
    let local_in_scope = vec![ScopedRecord::live(
        "shared-id",
        "scope-a",
        "tenant-1",
        "dig-local",
        10,
    )];
    let plan_retire = plan_exchange(&cfg, &local_in_scope, &remote, Some(&policy), &gate, 20);
    assert_eq!(plan_retire.retire_local, vec!["shared-id".to_owned()]);
    assert!(!plan_retire.converged());
    assert_eq!(
        plan_retire.divergence,
        vec![Divergence {
            record_id: "shared-id".to_owned(),
            kind: DivergenceKind::DeletedByPolicy,
        }]
    );
}

#[test]
fn content_mismatch_blocks_convergence_while_out_of_bounds_mismatch_is_tolerated() {
    let cfg = SyncScopeConfig::new("scope-a", "tenant-1");
    let policy = full_trust_policy("scope-a", None);
    let gate = GateEvidence::all_pass();

    let local = vec![ScopedRecord::live(
        "fork-id", "scope-a", "tenant-1", "dig-A", 10,
    )];
    let remote = vec![ScopedRecord::live(
        "fork-id", "scope-a", "tenant-1", "dig-B", 10,
    )];
    let plan = plan_exchange(&cfg, &local, &remote, Some(&policy), &gate, 20);
    assert!(plan.is_empty());
    assert!(!plan.converged());
    assert_eq!(plan.actionable_divergence_count(), 1);
    assert_eq!(
        plan.divergence,
        vec![Divergence {
            record_id: "fork-id".to_owned(),
            kind: DivergenceKind::ContentMismatch,
        }]
    );

    // If remote record is unauthorized, divergence is reported as tolerated NotAuthorized.
    let mut remote_unauth = ScopedRecord::live("fork-id", "scope-a", "tenant-1", "dig-B", 10);
    remote_unauth.authorized = false;
    let plan_unauth = plan_exchange(&cfg, &local, &[remote_unauth], Some(&policy), &gate, 20);
    assert!(plan_unauth.converged());
    assert_eq!(plan_unauth.tolerated_divergence_count(), 1);
    assert_eq!(
        plan_unauth.divergence,
        vec![Divergence {
            record_id: "fork-id".to_owned(),
            kind: DivergenceKind::NotAuthorized,
        }]
    );
}

#[test]
fn capacity_orders_oldest_first_exempts_tombstones_and_dedups_first_occurrence() {
    let cfg = SyncScopeConfig::new("scope-a", "tenant-1").with_capacity(2);
    let policy = full_trust_policy("scope-a", None);
    let gate = GateEvidence::all_pass();

    // Tombstone must not consume capacity; duplicate id keeps first occurrence (admitted_at=5).
    let local = vec![
        ScopedRecord::tombstone("tomb-1", "scope-a", "tenant-1", 1),
        ScopedRecord::live("rec-b", "scope-a", "tenant-1", "d1", 5),
        ScopedRecord::live("rec-b", "scope-a", "tenant-1", "d-dup-ignored", 999),
        ScopedRecord::live("rec-a", "scope-a", "tenant-1", "d2", 5),
        ScopedRecord::live("rec-c", "scope-a", "tenant-1", "d3", 10),
    ];
    let (kept, held_back) = within_capacity(&local, &cfg, 20);
    let kept_ids: Vec<&str> = kept.iter().map(|r| r.record_id.as_str()).collect();
    assert_eq!(kept_ids, vec!["rec-a", "rec-b"]);
    assert_eq!(held_back, vec!["rec-c".to_owned()]);

    // Remote has 1 live record already -> 1 slot left -> oldest tie-break winner rec-a pushes; rec-b and rec-c held at capacity.
    let remote = vec![ScopedRecord::live(
        "remote-existing",
        "scope-a",
        "tenant-1",
        "d0",
        1,
    )];
    let plan = plan_exchange(&cfg, &local, &remote, Some(&policy), &gate, 20);
    assert_eq!(plan.push_tombstones, vec!["tomb-1".to_owned()]);
    assert_eq!(plan.push_content, vec!["rec-a".to_owned()]);
    assert!(plan.divergence.contains(&Divergence {
        record_id: "rec-b".to_owned(),
        kind: DivergenceKind::HeldAtCapacity,
    }));
    assert!(plan.divergence.contains(&Divergence {
        record_id: "rec-c".to_owned(),
        kind: DivergenceKind::HeldAtCapacity,
    }));
}

#[test]
fn fully_trusted_peer_still_cannot_bypass_gate_or_policy_expiry() {
    let cfg = SyncScopeConfig::new("scope-a", "tenant-1");
    let rec = ScopedRecord::live("r-in", "scope-a", "tenant-1", "dig-1", 10);

    // Invalid signature fails inbound crossing even for FullyTrusted.
    let policy = full_trust_policy("scope-a", Some(100));
    let mut bad_gate = GateEvidence::all_pass();
    bad_gate.signature_valid = false;
    assert_eq!(
        crossing(
            &rec,
            ObjectKind::Content,
            &cfg,
            Some(&policy),
            Direction::Inbound,
            &bad_gate,
            50,
        ),
        Crossing::Withhold(Withhold::PeerDenied(DenyReason::GateNotPassed))
    );

    // Expired peer policy (now >= expires_at) denies crossing and surfaces as LinkDenied.
    let plan_expired = plan_exchange(
        &cfg,
        &[],
        &[rec],
        Some(&policy),
        &GateEvidence::all_pass(),
        100,
    );
    assert!(plan_expired.pull_content.is_empty());
    assert!(plan_expired.converged());
    assert_eq!(
        plan_expired.divergence,
        vec![Divergence {
            record_id: "r-in".to_owned(),
            kind: DivergenceKind::LinkDenied,
        }]
    );
}
