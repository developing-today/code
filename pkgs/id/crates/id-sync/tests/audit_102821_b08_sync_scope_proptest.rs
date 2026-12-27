//! Property-based tests for `id_sync::federation::slices::b08_sync_scope` (#10209).
//!
//! Covers `SyncScopeConfig::expired` boundaries, `exclusion` precedence order,
//! `within_capacity` oldest-first tie-breaking and tombstone non-consumption,
//! `crossing` policy/gate enforcement, and `plan_exchange` convergence,
//! content-mismatch detection, and tombstone retirement.

use std::collections::BTreeSet;

use id_sync::federation::slices::b08_sync_scope::{
    crossing, exclusion, plan_exchange, within_capacity, Crossing, DivergenceKind, Exclusion,
    ObjectKind, ScopedRecord, SyncScopeConfig, Withhold,
};
use id_sync::federation::slices::b31_peer_classes::{
    Direction, GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn full_policy(scope: &str) -> PeerPolicy {
    let mut ops = BTreeSet::new();
    ops.insert(Operation::AcceptData);
    ops.insert(Operation::SendData);
    PeerPolicy {
        peer_id: "peer-internal".to_owned(),
        class: PeerClass::FullyTrusted,
        operations: ops,
        relay_granted: false,
        scope: scope.to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

proptest! {
    #[test]
    fn expired_obeys_retention_and_record_expiry_boundaries(
        admitted_at in 0u64..=100_000,
        window in 1u64..=10_000,
        expires_delta in 1u64..=10_000,
    ) {
        let cfg = SyncScopeConfig::new("s1", "td1").with_retention(window);
        let mut rec = ScopedRecord::live("r1", "s1", "td1", "d1", admitted_at);

        // Before window elapses (including saturating underflow when now < admitted_at), not expired.
        prop_assert!(!cfg.expired(&rec, admitted_at));
        prop_assert!(!cfg.expired(&rec, admitted_at.saturating_sub(1)));
        prop_assert!(!cfg.expired(&rec, admitted_at + window - 1));
        // At exact window boundary, expired.
        prop_assert!(cfg.expired(&rec, admitted_at + window));

        // Explicit expires_at triggers expiry even without retention window.
        let cfg_no_ret = SyncScopeConfig::new("s1", "td1");
        let exp = admitted_at + expires_delta;
        rec.expires_at = Some(exp);
        prop_assert!(!cfg_no_ret.expired(&rec, exp - 1));
        prop_assert!(cfg_no_ret.expired(&rec, exp));
    }

    #[test]
    fn exclusion_enforces_strict_precedence_and_tombstone_rule(
        admitted_at in 0u64..=10_000,
        window in 1u64..=500,
    ) {
        let cfg = SyncScopeConfig::new("s1", "td1").with_retention(window);
        let now = admitted_at + window; // expired

        // All violations present -> OutsideScope wins.
        let mut rec = ScopedRecord::tombstone("r1", "other-scope", "other-td", admitted_at);
        rec.authorized = false;
        prop_assert_eq!(
            exclusion(&rec, ObjectKind::Content, &cfg, now),
            Some(Exclusion::OutsideScope)
        );

        // Fix scope -> TenantBoundary wins.
        rec.scope = "s1".to_owned();
        prop_assert_eq!(
            exclusion(&rec, ObjectKind::Content, &cfg, now),
            Some(Exclusion::TenantBoundary)
        );

        // Fix trust domain -> NotAuthorized wins.
        rec.trust_domain = "td1".to_owned();
        prop_assert_eq!(
            exclusion(&rec, ObjectKind::Content, &cfg, now),
            Some(Exclusion::NotAuthorized)
        );

        // Fix authorized -> DeletedByPolicy for Content, ExpiredRetention for Tombstone.
        rec.authorized = true;
        prop_assert_eq!(
            exclusion(&rec, ObjectKind::Content, &cfg, now),
            Some(Exclusion::DeletedByPolicy)
        );
        prop_assert_eq!(
            exclusion(&rec, ObjectKind::Tombstone, &cfg, now),
            Some(Exclusion::ExpiredRetention)
        );

        // Before expiry, tombstone crosses (None) while Content is still DeletedByPolicy.
        let before = admitted_at + window - 1;
        prop_assert_eq!(exclusion(&rec, ObjectKind::Tombstone, &cfg, before), None);
        prop_assert_eq!(
            exclusion(&rec, ObjectKind::Content, &cfg, before),
            Some(Exclusion::DeletedByPolicy)
        );
    }

    #[test]
    fn within_capacity_orders_oldest_first_and_ignores_tombstones(
        capacity in 0usize..=6,
        admitted_times in prop::collection::vec(0u64..=1_000, 1..=12),
    ) {
        let cfg = SyncScopeConfig::new("s1", "td1").with_capacity(capacity);
        let mut records = Vec::new();
        for (idx, &t) in admitted_times.iter().enumerate() {
            records.push(ScopedRecord::live(
                format!("rec-{idx:02}"),
                "s1",
                "td1",
                format!("dig-{idx}"),
                t,
            ));
        }
        // Add a tombstone that must never consume capacity.
        records.push(ScopedRecord::tombstone("tomb-00", "s1", "td1", 0));

        let (kept, held_back) = within_capacity(&records, &cfg, 500);
        let live_count = admitted_times.len();
        prop_assert_eq!(kept.len(), live_count.min(capacity));
        prop_assert_eq!(kept.len() + held_back.len(), live_count);

        for pair in kept.windows(2) {
            let a = pair[0];
            let b = pair[1];
            prop_assert!((a.admitted_at, &a.record_id) <= (b.admitted_at, &b.record_id));
        }
    }

    #[test]
    fn plan_exchange_converges_on_equal_snapshots_and_detects_mismatch_and_tombstone(
        admitted_at in 0u64..=10_000,
    ) {
        let cfg = SyncScopeConfig::new("s1", "td1").with_capacity(16);
        let policy = full_policy("s1");
        let gate = GateEvidence::all_pass();

        let r_same = ScopedRecord::live("a-same", "s1", "td1", "digest-1", admitted_at);
        let equal_plan = plan_exchange(
            &cfg,
            std::slice::from_ref(&r_same),
            std::slice::from_ref(&r_same),
            Some(&policy),
            &gate,
            admitted_at,
        );
        prop_assert!(equal_plan.is_empty());
        prop_assert!(equal_plan.converged());
        prop_assert_eq!(equal_plan.pending_transfer_count(), 0);

        // Content mismatch is non-tolerated and does not converge.
        let r_local_diff = ScopedRecord::live("b-diff", "s1", "td1", "digest-local", admitted_at);
        let r_remote_diff = ScopedRecord::live("b-diff", "s1", "td1", "digest-remote", admitted_at);
        let mismatch_plan = plan_exchange(
            &cfg,
            &[r_local_diff],
            &[r_remote_diff],
            Some(&policy),
            &gate,
            admitted_at,
        );
        prop_assert!(!mismatch_plan.converged());
        prop_assert_eq!(mismatch_plan.actionable_divergence_count(), 1);
        prop_assert!(mismatch_plan
            .divergence
            .iter()
            .any(|d| d.record_id == "b-diff" && d.kind == DivergenceKind::ContentMismatch));

        // Remote tombstone retires local content without pushing content.
        let r_local_live = ScopedRecord::live("c-del", "s1", "td1", "digest-live", admitted_at);
        let r_remote_tomb = ScopedRecord::tombstone("c-del", "s1", "td1", admitted_at);
        let tomb_plan = plan_exchange(
            &cfg,
            &[r_local_live],
            &[r_remote_tomb],
            Some(&policy),
            &gate,
            admitted_at,
        );
        prop_assert!(tomb_plan.push_content.is_empty());
        prop_assert_eq!(tomb_plan.retire_local, vec!["c-del".to_owned()]);

        // Missing policy denies crossing via PeerDenied.
        let denied = crossing(
            &r_same,
            ObjectKind::Content,
            &cfg,
            None,
            Direction::Inbound,
            &gate,
            admitted_at,
        );
        prop_assert!(!denied.is_cross());
        prop_assert!(matches!(
            denied,
            Crossing::Withhold(Withhold::PeerDenied(_))
        ));
    }
}
