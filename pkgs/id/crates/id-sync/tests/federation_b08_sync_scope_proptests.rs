//! Property-based tests for `id_sync::federation::slices::b08_sync_scope`.
//!
//! Covers authorized convergence bounds, fixed exclusion precedence, retention
//! and expiry boundaries, `crossing` integration with B31 peer-class policy,
//! `within_capacity` deterministic oldest-first ordering (tombstone-exempt),
//! and `plan_exchange` convergence, tombstone retirement, and mismatch detection.

use std::collections::BTreeSet;

use id_sync::federation::slices::b08_sync_scope::{
    Crossing, DivergenceKind, Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, Withhold,
    crossing, exclusion, plan_exchange, within_capacity,
};
use id_sync::federation::slices::b31_peer_classes::{
    Direction, GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn full_policy(class: PeerClass) -> PeerPolicy {
    let mut ops = BTreeSet::new();
    ops.insert(Operation::AcceptData);
    ops.insert(Operation::SendData);
    PeerPolicy {
        peer_id: String::from("peer-b08"),
        class,
        operations: ops,
        relay_granted: false,
        scope: String::from("scope-a"),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn exclusion_precedence_and_retention_boundaries_hold(
        admitted_at in 0u64..100_000u64,
        window in 1u64..10_000u64,
        wrong_scope in any::<bool>(),
        wrong_domain in any::<bool>(),
        authorized in any::<bool>(),
        is_tombstone in any::<bool>(),
        past_window in any::<bool>(),
        obj_is_content in any::<bool>(),
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "domain-a").with_retention(window);
        let scope = if wrong_scope { "scope-b" } else { "scope-a" };
        let domain = if wrong_domain { "domain-b" } else { "domain-a" };
        let mut rec = if is_tombstone {
            ScopedRecord::tombstone("rec-1", scope, domain, admitted_at)
        } else {
            ScopedRecord::live("rec-1", scope, domain, "dig-1", admitted_at)
        };
        rec.authorized = authorized;

        let now = if past_window {
            admitted_at.saturating_add(window)
        } else {
            admitted_at.saturating_add(window - 1)
        };
        let obj = if obj_is_content {
            ObjectKind::Content
        } else {
            ObjectKind::Tombstone
        };

        let expected = if wrong_scope {
            Some(Exclusion::OutsideScope)
        } else if wrong_domain {
            Some(Exclusion::TenantBoundary)
        } else if !authorized {
            Some(Exclusion::NotAuthorized)
        } else if obj == ObjectKind::Content && is_tombstone {
            Some(Exclusion::DeletedByPolicy)
        } else if past_window {
            Some(Exclusion::ExpiredRetention)
        } else {
            None
        };
        prop_assert_eq!(exclusion(&rec, obj, &cfg, now), expected);

        if let Some(ex) = expected {
            // Excluded records are withheld before peer policy is consulted.
            let trusted = full_policy(PeerClass::FullyTrusted);
            prop_assert_eq!(
                crossing(
                    &rec,
                    obj,
                    &cfg,
                    Some(&trusted),
                    Direction::Inbound,
                    &GateEvidence::all_pass(),
                    now,
                ),
                Crossing::Withhold(Withhold::Excluded(ex))
            );
        }
    }

    #[test]
    fn within_capacity_selects_oldest_live_records_and_exempts_tombstones(
        capacity in 0usize..=8usize,
        entries in prop::collection::vec((0u64..500u64, any::<bool>()), 0..16),
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "domain-a").with_capacity(capacity);
        let records: Vec<ScopedRecord> = entries
            .iter()
            .enumerate()
            .map(|(idx, (admitted_at, is_tombstone))| {
                let id = format!("rec-{idx:02}");
                if *is_tombstone {
                    ScopedRecord::tombstone(id, "scope-a", "domain-a", *admitted_at)
                } else {
                    ScopedRecord::live(id, "scope-a", "domain-a", "dig", *admitted_at)
                }
            })
            .collect();

        let live_count = entries.iter().filter(|(_, tomb)| !*tomb).count();
        let (kept, held_back) = within_capacity(&records, &cfg, 1_000);

        prop_assert!(kept.len() <= capacity);
        prop_assert_eq!(kept.len() + held_back.len(), live_count);
        for r in &kept {
            prop_assert!(!r.is_tombstone());
        }
        for pair in kept.windows(2) {
            let lhs = (pair[0].admitted_at, pair[0].record_id.as_str());
            let rhs = (pair[1].admitted_at, pair[1].record_id.as_str());
            prop_assert!(lhs < rhs);
        }
    }

    #[test]
    fn plan_exchange_converges_on_identical_and_retires_tombstoned_local_content(
        admitted_at in 0u64..10_000u64,
        digest_a in "[a-f0-9]{4,12}",
        mut digest_b in "[a-f0-9]{4,12}",
    ) {
        if digest_a == digest_b {
            digest_b.push('0');
        }
        let cfg = SyncScopeConfig::new("scope-a", "domain-a").with_capacity(16);
        let policy = full_policy(PeerClass::FullyTrusted);
        let gate = GateEvidence::all_pass();

        let rec_a = ScopedRecord::live("r1", "scope-a", "domain-a", digest_a.as_str(), admitted_at);
        let same_plan = plan_exchange(&cfg, &[rec_a.clone()], &[rec_a.clone()], Some(&policy), &gate, admitted_at);
        prop_assert!(same_plan.is_empty());
        prop_assert!(same_plan.converged());

        // Remote tombstone retires local live content instead of pushing content back.
        let remote_tomb = ScopedRecord::tombstone("r1", "scope-a", "domain-a", admitted_at);
        let tomb_plan = plan_exchange(&cfg, &[rec_a.clone()], &[remote_tomb], Some(&policy), &gate, admitted_at);
        prop_assert!(tomb_plan.has_pending_transfer());
        prop_assert!(tomb_plan.retire_local.contains(&String::from("r1")));
        prop_assert!(tomb_plan.push_content.is_empty());

        // Different digests for the same live record id report non-tolerated ContentMismatch.
        let rec_b = ScopedRecord::live("r1", "scope-a", "domain-a", digest_b.as_str(), admitted_at);
        let mismatch_plan = plan_exchange(&cfg, &[rec_a], &[rec_b], Some(&policy), &gate, admitted_at);
        prop_assert!(!mismatch_plan.converged());
        prop_assert!(
            mismatch_plan
                .divergence
                .iter()
                .any(|d| d.record_id == "r1" && d.kind == DivergenceKind::ContentMismatch)
        );
    }
}
