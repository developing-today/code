//! Property-based tests for `id_sync::federation::slices::b08_sync_scope`:
//! `exclusion` precedence and retention boundaries, `within_capacity` deterministic
//! oldest-first selection and tombstone exclusion, `crossing` peer-class gating, and
//! `plan_exchange` convergence and capacity-hold invariants.

use std::collections::BTreeSet;

use id_sync::federation::slices::b08_sync_scope::{
    Crossing, DivergenceKind, Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, Withhold,
    crossing, exclusion, plan_exchange, within_capacity,
};
use id_sync::federation::slices::b31_peer_classes::{
    Direction, GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn allow_policy(scope: &str) -> PeerPolicy {
    let mut operations = BTreeSet::new();
    operations.insert(Operation::SendData);
    operations.insert(Operation::AcceptData);
    PeerPolicy {
        peer_id: "peer-1".to_owned(),
        class: PeerClass::FullyTrusted,
        operations,
        relay_granted: false,
        scope: scope.to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

proptest! {
    #[test]
    fn exclusion_enforces_precedence_tombstone_and_retention_boundaries(
        admitted_at in 0u64..100_000u64,
        retention in 1u64..10_000u64,
    ) {
        let cfg = SyncScopeConfig::new("notes", "team-a")
            .with_capacity(16)
            .with_retention(retention);

        // Wrong scope takes precedence over everything else.
        let mut wrong_scope = ScopedRecord::live("r1", "other", "team-b", "d1", admitted_at);
        wrong_scope.authorized = false;
        prop_assert_eq!(
            exclusion(&wrong_scope, ObjectKind::Content, &cfg, admitted_at),
            Some(Exclusion::OutsideScope)
        );

        // Wrong trust_domain takes precedence over unauthorized.
        let mut wrong_tenant = ScopedRecord::live("r2", "notes", "team-b", "d2", admitted_at);
        wrong_tenant.authorized = false;
        prop_assert_eq!(
            exclusion(&wrong_tenant, ObjectKind::Content, &cfg, admitted_at),
            Some(Exclusion::TenantBoundary)
        );

        // Unauthorized in-bound record returns NotAuthorized.
        let mut unauth = ScopedRecord::live("r3", "notes", "team-a", "d3", admitted_at);
        unauth.authorized = false;
        prop_assert_eq!(
            exclusion(&unauth, ObjectKind::Content, &cfg, admitted_at),
            Some(Exclusion::NotAuthorized)
        );

        // Tombstone content is excluded (DeletedByPolicy), but Tombstone object kind is allowed.
        let tomb = ScopedRecord::tombstone("r4", "notes", "team-a", admitted_at);
        prop_assert_eq!(
            exclusion(&tomb, ObjectKind::Content, &cfg, admitted_at),
            Some(Exclusion::DeletedByPolicy)
        );
        prop_assert_eq!(exclusion(&tomb, ObjectKind::Tombstone, &cfg, admitted_at), None);

        // Exact retention boundary: retained at `admitted_at + retention - 1`, expired at `admitted_at + retention`.
        let live = ScopedRecord::live("r5", "notes", "team-a", "d5", admitted_at);
        prop_assert_eq!(
            exclusion(&live, ObjectKind::Content, &cfg, admitted_at + retention - 1),
            None
        );
        prop_assert_eq!(
            exclusion(&live, ObjectKind::Content, &cfg, admitted_at + retention),
            Some(Exclusion::ExpiredRetention)
        );
    }

    #[test]
    fn within_capacity_selects_oldest_live_records_and_ignores_tombstones(
        capacity in 0usize..=6,
        timestamps in prop::collection::vec(0u64..10_000u64, 1..=12),
    ) {
        let cfg = SyncScopeConfig::new("notes", "team-a").with_capacity(capacity);
        let mut records: Vec<ScopedRecord> = timestamps
            .iter()
            .enumerate()
            .map(|(i, ts)| ScopedRecord::live(format!("rec-{i:02}"), "notes", "team-a", "dig", *ts))
            .collect();
        // Add tombstones that must not consume live capacity.
        records.push(ScopedRecord::tombstone("tomb-0", "notes", "team-a", 0));
        records.push(ScopedRecord::tombstone("tomb-1", "notes", "team-a", 1));

        let (kept, held_back) = within_capacity(&records, &cfg, 20_000);
        let total_live = timestamps.len();
        prop_assert_eq!(kept.len(), capacity.min(total_live));
        prop_assert_eq!(kept.len() + held_back.len(), total_live);

        // Kept records are sorted oldest-first (ties by record_id).
        for win in kept.windows(2) {
            prop_assert!(
                (win[0].admitted_at, &win[0].record_id) <= (win[1].admitted_at, &win[1].record_id)
            );
        }
    }

    #[test]
    fn plan_exchange_converges_on_identical_snapshots_and_respects_capacity_and_policy(
        capacity in 1usize..=4,
        extra in 1usize..=4,
    ) {
        let cfg = SyncScopeConfig::new("notes", "team-a").with_capacity(capacity);
        let policy = allow_policy("notes");
        let gate = GateEvidence::all_pass();

        let local: Vec<ScopedRecord> = (0..(capacity + extra))
            .map(|i| ScopedRecord::live(format!("rec-{i:02}"), "notes", "team-a", "d", i as u64))
            .collect();

        // Identical local and remote snapshots yield a converged plan with zero transfers.
        let same_plan = plan_exchange(&cfg, &local, &local, Some(&policy), &gate, 1_000);
        prop_assert!(same_plan.converged());
        prop_assert_eq!(same_plan.pending_transfer_count(), 0);

        // Pushing into an empty remote fills up to `capacity` and holds the rest at capacity.
        let push_plan = plan_exchange(&cfg, &local, &[], Some(&policy), &gate, 1_000);
        prop_assert_eq!(push_plan.push_content.len(), capacity);
        let held_count = push_plan
            .divergence
            .iter()
            .filter(|d| d.kind == DivergenceKind::HeldAtCapacity)
            .count();
        prop_assert_eq!(held_count, extra);

        // Without a peer policy, crossing withholds (PeerDenied) and plan_exchange transfers nothing.
        prop_assert!(matches!(
            crossing(
                &local[0],
                ObjectKind::Content,
                &cfg,
                None,
                Direction::Outbound,
                &gate,
                1_000,
            ),
            Crossing::Withhold(Withhold::PeerDenied(_))
        ));
        let denied_plan = plan_exchange(&cfg, &local, &[], None, &gate, 1_000);
        prop_assert_eq!(denied_plan.pending_transfer_count(), 0);
    }
}
