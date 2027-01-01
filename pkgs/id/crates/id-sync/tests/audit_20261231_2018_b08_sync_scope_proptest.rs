//! Property-based audit suite for `id_sync::federation::slices::b08_sync_scope`:
//! retention & `expires_at` boundaries, whitespace/empty config rejection,
//! `Exclusion` / `DivergenceKind` label & tolerated partitioning, `crossing`
//! precedence over peer policy and gate evidence, cross-tenant tombstone
//! protection, content-mismatch vs boundary-exclusion rules, duplicate-ID
//! first-wins semantics, and `capacity == 0` / counter invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::federation::slices::b08_sync_scope::{
    Crossing, DEFAULT_CAPACITY, DivergenceKind, Exclusion, ObjectKind, ScopedRecord,
    SyncScopeConfig, Withhold, crossing, exclusion, plan_exchange, within_capacity,
};
use id_sync::federation::slices::b31_peer_classes::{
    Direction, GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn full_policy(scope: &str) -> PeerPolicy {
    let mut operations = BTreeSet::new();
    operations.insert(Operation::SendData);
    operations.insert(Operation::AcceptData);
    PeerPolicy {
        peer_id: "peer-audit".to_owned(),
        class: PeerClass::FullyTrusted,
        operations,
        relay_granted: false,
        scope: scope.to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

#[test]
fn exclusion_and_divergence_kind_labels_and_tolerated_partition_are_complete() {
    let objects = [ObjectKind::Content, ObjectKind::Tombstone];
    let obj_labels: BTreeSet<&str> = objects.iter().map(|o| o.as_str()).collect();
    assert_eq!(obj_labels.len(), objects.len());
    assert!(obj_labels.iter().all(|s| !s.is_empty()));

    let exclusions = [
        Exclusion::OutsideScope,
        Exclusion::TenantBoundary,
        Exclusion::NotAuthorized,
        Exclusion::DeletedByPolicy,
        Exclusion::ExpiredRetention,
    ];
    let mut excl_labels = BTreeSet::new();
    let mut excl_displays = BTreeSet::new();
    for e in exclusions {
        assert!(!e.as_str().is_empty());
        assert!(!e.to_string().is_empty());
        assert!(excl_labels.insert(e.as_str()));
        assert!(excl_displays.insert(e.to_string()));
        let dk = e.divergence_kind();
        assert_eq!(dk.as_str(), e.as_str());
        if e == Exclusion::DeletedByPolicy {
            assert!(!dk.is_tolerated());
        } else {
            assert!(dk.is_tolerated());
        }
    }

    let all_kinds = [
        DivergenceKind::MissingRemote,
        DivergenceKind::MissingLocal,
        DivergenceKind::ContentMismatch,
        DivergenceKind::DeletedByPolicy,
        DivergenceKind::OutsideScope,
        DivergenceKind::TenantBoundary,
        DivergenceKind::NotAuthorized,
        DivergenceKind::ExpiredRetention,
        DivergenceKind::HeldAtCapacity,
        DivergenceKind::LinkDenied,
    ];
    let mut kind_labels = BTreeSet::new();
    let mut kind_displays = BTreeSet::new();
    for k in all_kinds {
        assert!(!k.as_str().is_empty());
        assert!(!k.to_string().is_empty());
        assert!(kind_labels.insert(k.as_str()));
        assert!(kind_displays.insert(k.to_string()));
    }
    assert_eq!(
        SyncScopeConfig::new("notes", "team-a").capacity,
        DEFAULT_CAPACITY
    );
}

proptest! {
    #[test]
    fn config_expiry_handles_record_expires_at_retention_and_saturating_clock(
        admitted_at in 10u64..100_000u64,
        retention in 1u64..10_000u64,
        ttl in 1u64..10_000u64,
    ) {
        let cfg = SyncScopeConfig::new("notes", "team-a").with_retention(retention);
        let mut rec = ScopedRecord::live("r1", "notes", "team-a", "dig-1", admitted_at);

        // Clock earlier than admission saturates to age 0, so positive retention does not expire.
        prop_assert!(!cfg.expired(&rec, admitted_at - 1));
        prop_assert!(!cfg.expired(&rec, admitted_at + retention - 1));
        prop_assert!(cfg.expired(&rec, admitted_at + retention));

        // Zero retention expires immediately even when now <= admitted_at.
        let zero_ret = SyncScopeConfig::new("notes", "team-a").with_retention(0);
        prop_assert!(zero_ret.expired(&rec, admitted_at));
        prop_assert!(zero_ret.expired(&rec, admitted_at - 1));

        // Record's own `expires_at` expires at exact boundary even without config retention.
        let no_ret = SyncScopeConfig::new("notes", "team-a");
        let exp = admitted_at + ttl;
        rec.expires_at = Some(exp);
        prop_assert!(!no_ret.expired(&rec, exp - 1));
        prop_assert!(no_ret.expired(&rec, exp));
        prop_assert!(no_ret.expired(&rec, u64::MAX));
    }

    #[test]
    fn whitespace_config_scope_or_trust_domain_always_excludes_records(
        ws_len in 0usize..=4,
        admitted_at in 0u64..10_000u64,
    ) {
        let blanks: String = " ".repeat(ws_len);
        let bad_scope_cfg = SyncScopeConfig::new(blanks.clone(), "team-a");
        let rec_matching_blank_scope = ScopedRecord::live("r1", blanks.clone(), "team-a", "d1", admitted_at);
        prop_assert_eq!(
            exclusion(&rec_matching_blank_scope, ObjectKind::Content, &bad_scope_cfg, admitted_at),
            Some(Exclusion::OutsideScope)
        );

        let bad_tenant_cfg = SyncScopeConfig::new("notes", blanks.clone());
        let rec_matching_blank_tenant = ScopedRecord::live("r2", "notes", blanks, "d2", admitted_at);
        prop_assert_eq!(
            exclusion(&rec_matching_blank_tenant, ObjectKind::Content, &bad_tenant_cfg, admitted_at),
            Some(Exclusion::TenantBoundary)
        );
    }

    #[test]
    fn crossing_evaluates_exclusion_before_peer_policy_and_gate(
        admitted_at in 0u64..50_000u64,
        inbound in any::<bool>(),
    ) {
        let cfg = SyncScopeConfig::new("notes", "team-a").with_retention(100);
        let direction = if inbound { Direction::Inbound } else { Direction::Outbound };
        let empty_gate = GateEvidence::default();
        prop_assert!(!empty_gate.passed());

        // Excluded record returns Withhold::Excluded even with None policy and failing gate.
        let wrong_tenant = ScopedRecord::live("r1", "notes", "other-tenant", "d1", admitted_at);
        let verdict = crossing(
            &wrong_tenant,
            ObjectKind::Content,
            &cfg,
            None,
            direction,
            &empty_gate,
            admitted_at,
        );
        prop_assert!(!verdict.is_cross());
        prop_assert_eq!(
            verdict.withhold_reason(),
            Some(Withhold::Excluded(Exclusion::TenantBoundary))
        );

        // In-bound record with None policy returns Withhold::PeerDenied.
        let valid = ScopedRecord::live("r2", "notes", "team-a", "d2", admitted_at);
        let denied = crossing(
            &valid,
            ObjectKind::Content,
            &cfg,
            None,
            direction,
            &GateEvidence::all_pass(),
            admitted_at,
        );
        prop_assert!(!denied.is_cross());
        prop_assert!(matches!(denied, Crossing::Withhold(Withhold::PeerDenied(_))));

        // In-bound record with full policy + all_pass gate crosses cleanly.
        let policy = full_policy("notes");
        let allowed = crossing(
            &valid,
            ObjectKind::Content,
            &cfg,
            Some(&policy),
            direction,
            &GateEvidence::all_pass(),
            admitted_at,
        );
        prop_assert!(allowed.is_cross());
        prop_assert_eq!(allowed.withhold_reason(), None);
    }

    #[test]
    fn plan_exchange_protects_cross_boundary_records_from_remote_tombstones(
        admitted_at in 0u64..50_000u64,
        id_suffix in 0u32..1_000u32,
    ) {
        let cfg = SyncScopeConfig::new("notes", "team-a");
        let policy = full_policy("notes");
        let gate = GateEvidence::all_pass();

        let id_in_scope = format!("in-{id_suffix}");
        let id_other_tenant = format!("tenant-{id_suffix}");
        let id_both_tomb = format!("both-{id_suffix}");
        let id_local_tomb = format!("ltomb-{id_suffix}");

        let local = vec![
            ScopedRecord::live(&id_in_scope, "notes", "team-a", "dig-live", admitted_at),
            ScopedRecord::live(&id_other_tenant, "notes", "team-b", "dig-secret", admitted_at),
            ScopedRecord::tombstone(&id_both_tomb, "notes", "team-a", admitted_at),
            ScopedRecord::tombstone(&id_local_tomb, "notes", "team-a", admitted_at),
        ];
        let remote = vec![
            ScopedRecord::tombstone(&id_in_scope, "notes", "team-a", admitted_at),
            ScopedRecord::tombstone(&id_other_tenant, "notes", "team-a", admitted_at),
            ScopedRecord::tombstone(&id_both_tomb, "notes", "team-a", admitted_at),
            ScopedRecord::live(&id_local_tomb, "notes", "team-a", "dig-old", admitted_at),
        ];

        let plan = plan_exchange(&cfg, &local, &remote, Some(&policy), &gate, admitted_at);

        // In-scope live record is retired by remote tombstone.
        prop_assert!(plan.retire_local.contains(&id_in_scope));
        // Cross-tenant live record MUST NOT be retired by remote tombstone.
        prop_assert!(!plan.retire_local.contains(&id_other_tenant));
        let tenant_boundary_divergence = plan.divergence.iter().any(|d| {
            d.record_id == id_other_tenant && d.kind == DivergenceKind::TenantBoundary
        });
        prop_assert!(tenant_boundary_divergence);
        // Local tombstone pushes tombstone to remote live record, never content.
        prop_assert!(plan.push_tombstones.contains(&id_local_tomb));
        prop_assert!(!plan.push_content.contains(&id_local_tomb));
        // Both-tombstone record produces no transfer and no divergence.
        prop_assert!(!plan.divergence.iter().any(|d| d.record_id == id_both_tomb));
        prop_assert!(!plan.converged());
        prop_assert_eq!(
            plan.tolerated_divergence_count() + plan.actionable_divergence_count(),
            plan.divergence.len()
        );
    }

    #[test]
    fn plan_exchange_distinguishes_content_mismatch_from_boundary_exclusion(
        admitted_at in 0u64..50_000u64,
        dig_a in "[a-f0-9]{4,8}",
        dig_b in "[a-f0-9]{4,8}",
    ) {
        prop_assume!(dig_a != dig_b);
        let cfg = SyncScopeConfig::new("notes", "team-a").with_retention(500);
        let policy = full_policy("notes");
        let gate = GateEvidence::all_pass();

        // Both sides in-bounds with different digests => ContentMismatch (actionable, not converged).
        let local_in = vec![ScopedRecord::live("rec-1", "notes", "team-a", &dig_a, admitted_at)];
        let remote_in = vec![ScopedRecord::live("rec-1", "notes", "team-a", &dig_b, admitted_at)];
        let mismatch_plan = plan_exchange(&cfg, &local_in, &remote_in, Some(&policy), &gate, admitted_at);
        prop_assert!(mismatch_plan.is_empty());
        prop_assert!(!mismatch_plan.has_pending_transfer());
        prop_assert_eq!(mismatch_plan.pending_transfer_count(), 0);
        prop_assert!(!mismatch_plan.converged());
        prop_assert_eq!(mismatch_plan.actionable_divergence_count(), 1);
        prop_assert_eq!(mismatch_plan.tolerated_divergence_count(), 0);
        prop_assert_eq!(mismatch_plan.divergence[0].kind, DivergenceKind::ContentMismatch);

        // One side outside trust domain with different digest => tolerated TenantBoundary, converged.
        let remote_other = vec![ScopedRecord::live("rec-1", "notes", "team-b", &dig_b, admitted_at)];
        let boundary_plan = plan_exchange(&cfg, &local_in, &remote_other, Some(&policy), &gate, admitted_at);
        prop_assert!(boundary_plan.is_empty());
        prop_assert!(boundary_plan.converged());
        prop_assert_eq!(boundary_plan.actionable_divergence_count(), 0);
        prop_assert_eq!(boundary_plan.tolerated_divergence_count(), 1);
        prop_assert_eq!(boundary_plan.divergence[0].kind, DivergenceKind::TenantBoundary);
    }

    #[test]
    fn duplicate_ids_use_first_wins_and_capacity_zero_holds_content_but_allows_tombstones(
        count in 1usize..=6,
        admitted_at in 0u64..10_000u64,
    ) {
        let cfg = SyncScopeConfig::new("notes", "team-a").with_capacity(0);
        let policy = full_policy("notes");
        let gate = GateEvidence::all_pass();

        let mut local = Vec::new();
        for i in 0..count {
            // First occurrence is valid live; duplicate has different digest and should be ignored.
            local.push(ScopedRecord::live(format!("live-{i:02}"), "notes", "team-a", "first", admitted_at + u64::try_from(i).unwrap()));
            local.push(ScopedRecord::live(format!("live-{i:02}"), "notes", "team-a", "second", admitted_at + 999));
        }
        let (kept, held) = within_capacity(&local, &cfg, admitted_at + 100);
        prop_assert!(kept.is_empty());
        prop_assert_eq!(held.len(), count);

        // With capacity 0, live records are HeldAtCapacity (tolerated) while tombstones still cross.
        let mut local_with_tomb = local.clone();
        local_with_tomb.push(ScopedRecord::tombstone("tomb-00", "notes", "team-a", admitted_at));
        let plan = plan_exchange(&cfg, &local_with_tomb, &[], Some(&policy), &gate, admitted_at + 100);
        prop_assert!(plan.push_content.is_empty());
        prop_assert_eq!(plan.push_tombstones.as_slice(), &["tomb-00".to_owned()]);
        prop_assert_eq!(plan.pending_transfer_count(), 1);
        prop_assert_eq!(plan.tolerated_divergence_count(), count);
        prop_assert_eq!(plan.actionable_divergence_count(), 0);

        // Without tombstones, capacity-held live records are tolerated so plan is converged.
        let live_only_plan = plan_exchange(&cfg, &local, &[], Some(&policy), &gate, admitted_at + 100);
        prop_assert!(live_only_plan.is_empty());
        prop_assert!(live_only_plan.converged());
        prop_assert_eq!(live_only_plan.tolerated_divergence_count(), count);
    }
}
