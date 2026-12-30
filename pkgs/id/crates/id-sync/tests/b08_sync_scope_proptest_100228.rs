//! Property-based tests for [`id_sync::federation::slices::b08_sync_scope`].
//!
//! Covers fixed exclusion precedence, tombstone vs content crossing rules,
//! deterministic capacity selection with tombstone exemption, and exchange
//! planning convergence and cross-tenant isolation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::federation::slices::b08_sync_scope::{
    Crossing, Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, Withhold, crossing, exclusion,
    plan_exchange, within_capacity,
};
use id_sync::federation::slices::b31_peer_classes::{
    Direction, GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn full_policy() -> PeerPolicy {
    let mut ops = BTreeSet::new();
    ops.insert(Operation::AcceptData);
    ops.insert(Operation::SendData);
    PeerPolicy {
        peer_id: "peer-1".to_owned(),
        class: PeerClass::FullyTrusted,
        operations: ops,
        relay_granted: false,
        scope: "world:alpha".to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

proptest! {
    /// Exclusion precedence is fixed: `OutsideScope` > `TenantBoundary` >
    /// `NotAuthorized` > `DeletedByPolicy` (content only) > `ExpiredRetention`.
    #[test]
    fn exclusion_precedence_and_tombstone_crossing(
        wrong_scope in any::<bool>(),
        wrong_tenant in any::<bool>(),
        unauthorized in any::<bool>(),
        is_tombstone in any::<bool>(),
        expired in any::<bool>(),
        admitted_at in 10u64..=1_000u64,
    ) {
        let retention = 100u64;
        let now = if expired {
            admitted_at.saturating_add(retention)
        } else {
            admitted_at.saturating_add(retention - 1)
        };
        let cfg = SyncScopeConfig::new("world:alpha", "tenant-a").with_retention(retention);

        let scope = if wrong_scope { "world:beta" } else { "world:alpha" };
        let tenant = if wrong_tenant { "tenant-b" } else { "tenant-a" };
        let mut rec = if is_tombstone {
            ScopedRecord::tombstone("r1", scope, tenant, admitted_at)
        } else {
            ScopedRecord::live("r1", scope, tenant, "dig-1", admitted_at)
        };
        rec.authorized = !unauthorized;

        let expected_content = if wrong_scope {
            Some(Exclusion::OutsideScope)
        } else if wrong_tenant {
            Some(Exclusion::TenantBoundary)
        } else if unauthorized {
            Some(Exclusion::NotAuthorized)
        } else if is_tombstone {
            Some(Exclusion::DeletedByPolicy)
        } else if expired {
            Some(Exclusion::ExpiredRetention)
        } else {
            None
        };
        prop_assert_eq!(exclusion(&rec, ObjectKind::Content, &cfg, now), expected_content);

        // A tombstone object crosses even when content is DeletedByPolicy, provided
        // scope, tenant, authorization, and retention all hold.
        let expected_tombstone = if wrong_scope {
            Some(Exclusion::OutsideScope)
        } else if wrong_tenant {
            Some(Exclusion::TenantBoundary)
        } else if unauthorized {
            Some(Exclusion::NotAuthorized)
        } else if expired {
            Some(Exclusion::ExpiredRetention)
        } else {
            None
        };
        prop_assert_eq!(exclusion(&rec, ObjectKind::Tombstone, &cfg, now), expected_tombstone);

        let pol = full_policy();
        let gate = GateEvidence::all_pass();
        let verdict = crossing(&rec, ObjectKind::Content, &cfg, Some(&pol), Direction::Outbound, &gate, now);
        match expected_content {
            Some(ex) => prop_assert_eq!(verdict, Crossing::Withhold(Withhold::Excluded(ex))),
            None => prop_assert_eq!(verdict, Crossing::Cross),
        }
    }

    /// `within_capacity` keeps at most `config.capacity` live in-bound records
    /// ordered by `(admitted_at, record_id)` and excludes tombstones from capacity.
    #[test]
    fn within_capacity_respects_cap_and_order(
        cap in 0usize..=6usize,
        times in prop::collection::vec(1u64..=100u64, 1..=12),
    ) {
        let cfg = SyncScopeConfig::new("world:alpha", "tenant-a").with_capacity(cap);
        let mut records: Vec<ScopedRecord> = times
            .iter()
            .enumerate()
            .map(|(i, &t)| ScopedRecord::live(format!("rec-{i:02}"), "world:alpha", "tenant-a", format!("d-{i}"), t))
            .collect();
        // Add a tombstone that must not consume capacity.
        records.push(ScopedRecord::tombstone("tomb-0", "world:alpha", "tenant-a", 0));

        let (kept, held_back) = within_capacity(&records, &cfg, 500);
        let expected_kept = times.len().min(cap);
        prop_assert_eq!(kept.len(), expected_kept);
        prop_assert_eq!(kept.len() + held_back.len(), times.len());

        // Kept records are sorted by (admitted_at, record_id).
        for win in kept.windows(2) {
            prop_assert!((win[0].admitted_at, &win[0].record_id) <= (win[1].admitted_at, &win[1].record_id));
        }
    }

    /// `plan_exchange` never pushes or pulls cross-tenant records and converges
    /// when local and remote hold identical in-bound live sets.
    #[test]
    fn plan_exchange_isolates_cross_tenant_and_converges_on_identical_sets(
        count in 1usize..=5usize,
        now in 100u64..=1_000u64,
    ) {
        let cfg = SyncScopeConfig::new("world:alpha", "tenant-a").with_capacity(16);
        let pol = full_policy();
        let gate = GateEvidence::all_pass();

        let identical: Vec<ScopedRecord> = (0..count)
            .map(|i| ScopedRecord::live(format!("r-{i}"), "world:alpha", "tenant-a", format!("dig-{i}"), 10 + i as u64))
            .collect();
        let plan_same = plan_exchange(&cfg, &identical, &identical, Some(&pol), &gate, now);
        prop_assert!(plan_same.converged());
        prop_assert!(!plan_same.has_pending_transfer());

        // Cross-tenant record on remote is never pulled.
        let mut remote = identical.clone();
        remote.push(ScopedRecord::live("foreign", "world:alpha", "tenant-b", "dig-x", 50));
        let plan_foreign = plan_exchange(&cfg, &identical, &remote, Some(&pol), &gate, now);
        prop_assert!(!plan_foreign.pull_content.iter().any(|id| id == "foreign"));
        prop_assert!(!plan_foreign.push_content.iter().any(|id| id == "foreign"));
    }
}
