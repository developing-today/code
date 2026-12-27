//! Property-based tests for `id_sync::federation::slices::b08_sync_scope`.
//!
//! Covers `exclusion` fixed priority ordering, `within_capacity` deterministic
//! oldest-first selection and tombstone exclusion, `crossing` bounds + B31
//! peer-class gate enforcement, and `plan_exchange` convergence, permutation
//! determinism, tombstone retirement, content-mismatch reporting, and
//! tolerated-vs-actionable divergence conservation.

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
    let mut ops = BTreeSet::new();
    ops.insert(Operation::SendData);
    ops.insert(Operation::AcceptData);
    PeerPolicy {
        peer_id: "peer-1".to_owned(),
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
    fn exclusion_respects_fixed_priority_order_and_tombstone_content_split(
        scope in "[a-z]{1,8}",
        domain in "[a-z]{1,8}",
        admitted_at in 0u64..1_000_000u64,
        retention in 1u64..10_000u64,
        elapsed in 0u64..20_000u64,
        authorized in any::<bool>(),
        is_tombstone in any::<bool>(),
    ) {
        let cfg = SyncScopeConfig::new(scope.clone(), domain.clone()).with_retention(retention);
        prop_assert_eq!(cfg.capacity, DEFAULT_CAPACITY);

        let now = admitted_at.saturating_add(elapsed);

        // Wrong scope always yields OutsideScope first.
        let mut wrong_scope = ScopedRecord::live("r1", format!("{scope}-x"), domain.clone(), "d1", admitted_at);
        wrong_scope.authorized = false;
        prop_assert_eq!(
            exclusion(&wrong_scope, ObjectKind::Content, &cfg, now),
            Some(Exclusion::OutsideScope)
        );

        // Right scope, wrong domain yields TenantBoundary before NotAuthorized.
        let mut wrong_domain = ScopedRecord::live("r2", scope.clone(), format!("{domain}-x"), "d1", admitted_at);
        wrong_domain.authorized = false;
        prop_assert_eq!(
            exclusion(&wrong_domain, ObjectKind::Content, &cfg, now),
            Some(Exclusion::TenantBoundary)
        );

        // In-scope + in-domain record checks authorized -> tombstone(content) -> expired.
        let mut rec = if is_tombstone {
            ScopedRecord::tombstone("r3", scope, domain, admitted_at)
        } else {
            ScopedRecord::live("r3", scope, domain, "digest-a", admitted_at)
        };
        rec.authorized = authorized;

        let expired = cfg.expired(&rec, now);
        let content_ex = exclusion(&rec, ObjectKind::Content, &cfg, now);
        let tomb_ex = exclusion(&rec, ObjectKind::Tombstone, &cfg, now);

        if !authorized {
            prop_assert_eq!(content_ex, Some(Exclusion::NotAuthorized));
            prop_assert_eq!(tomb_ex, Some(Exclusion::NotAuthorized));
        } else if is_tombstone {
            prop_assert_eq!(content_ex, Some(Exclusion::DeletedByPolicy));
            if expired {
                prop_assert_eq!(tomb_ex, Some(Exclusion::ExpiredRetention));
            } else {
                prop_assert_eq!(tomb_ex, None);
            }
        } else if expired {
            prop_assert_eq!(content_ex, Some(Exclusion::ExpiredRetention));
            prop_assert_eq!(tomb_ex, Some(Exclusion::ExpiredRetention));
        } else {
            prop_assert_eq!(content_ex, None);
            prop_assert_eq!(tomb_ex, None);
        }

        if let Some(ex) = content_ex {
            prop_assert!(!ex.as_str().is_empty());
            prop_assert!(!ex.to_string().is_empty());
            prop_assert_eq!(ex.divergence_kind().as_str(), ex.as_str());
        }
    }

    #[test]
    fn within_capacity_selects_oldest_live_records_and_ignores_tombstones(
        specs in prop::collection::vec(("[a-z]{1,6}", 0u64..10_000u64, any::<bool>()), 0..24),
        cap in 0usize..12usize,
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "dom-a").with_capacity(cap);
        let records: Vec<ScopedRecord> = specs
            .into_iter()
            .map(|(id, admitted_at, is_tomb)| {
                if is_tomb {
                    ScopedRecord::tombstone(id, "scope-a", "dom-a", admitted_at)
                } else {
                    ScopedRecord::live(id, "scope-a", "dom-a", "dig", admitted_at)
                }
            })
            .collect();

        let (kept, held_back) = within_capacity(&records, &cfg, 50_000);
        prop_assert!(kept.len() <= cap);
        for r in &kept {
            prop_assert!(!r.is_tombstone());
        }
        // Kept records are sorted by (admitted_at, record_id).
        for pair in kept.windows(2) {
            let a = pair[0];
            let b = pair[1];
            prop_assert!((a.admitted_at, &a.record_id) <= (b.admitted_at, &b.record_id));
        }
        // If held_back is non-empty, kept must be at full capacity.
        if !held_back.is_empty() {
            prop_assert_eq!(kept.len(), cap);
        }
    }

    #[test]
    fn crossing_enforces_bounds_and_b31_peer_gate(
        admitted_at in 0u64..10_000u64,
        sig_ok in any::<bool>(),
        outbound in any::<bool>(),
    ) {
        let cfg = SyncScopeConfig::new("s1", "d1");
        let rec = ScopedRecord::live("r1", "s1", "d1", "dig1", admitted_at);
        let policy = full_policy("s1");
        let dir = if outbound { Direction::Outbound } else { Direction::Inbound };
        let gate = GateEvidence {
            signature_valid: sig_ok,
            signer_authorized: true,
            semantically_valid: true,
            scope_authorized: true,
        };

        let verdict = crossing(&rec, ObjectKind::Content, &cfg, Some(&policy), dir, &gate, admitted_at);
        if outbound || sig_ok {
            prop_assert_eq!(verdict, Crossing::Cross);
            prop_assert!(verdict.is_cross());
            prop_assert_eq!(verdict.withhold_reason(), None);
        } else {
            prop_assert!(!verdict.is_cross());
            prop_assert!(matches!(verdict.withhold_reason(), Some(Withhold::PeerDenied(_))));
        }

        // Absent policy always denies crossing.
        let no_policy = crossing(&rec, ObjectKind::Content, &cfg, None, dir, &GateEvidence::all_pass(), admitted_at);
        prop_assert!(!no_policy.is_cross());
    }

    #[test]
    fn plan_exchange_is_permutation_invariant_and_converges_on_equal_snapshots(
        items in prop::collection::vec(("[a-z]{1,5}", "[0-9a-f]{4}", 0u64..1_000u64), 0..16),
        cap in 1usize..16usize,
    ) {
        let cfg = SyncScopeConfig::new("s1", "d1").with_capacity(cap);
        let policy = full_policy("s1");
        let gate = GateEvidence::all_pass();

        let mut seen = BTreeSet::new();
        let mut records = Vec::new();
        for (id, dig, ts) in items {
            if seen.insert(id.clone()) {
                records.push(ScopedRecord::live(id, "s1", "d1", dig, ts));
            }
        }
        let mut reversed = records.clone();
        reversed.reverse();

        // Equal snapshots converge immediately with zero pending transfers.
        let eq_plan = plan_exchange(&cfg, &records, &reversed, Some(&policy), &gate, 2_000);
        prop_assert!(eq_plan.is_empty());
        prop_assert!(!eq_plan.has_pending_transfer());
        prop_assert_eq!(eq_plan.pending_transfer_count(), 0);
        prop_assert!(eq_plan.converged());
        prop_assert_eq!(
            eq_plan.tolerated_divergence_count() + eq_plan.actionable_divergence_count(),
            eq_plan.divergence.len()
        );

        // Permuting remote snapshot yields the exact same ExchangePlan.
        let split = records.len() / 2;
        let local_part = &records[..split];
        let remote_part = &records[split..];
        let mut remote_rev = remote_part.to_vec();
        remote_rev.reverse();

        let p1 = plan_exchange(&cfg, local_part, remote_part, Some(&policy), &gate, 2_000);
        let p2 = plan_exchange(&cfg, local_part, &remote_rev, Some(&policy), &gate, 2_000);
        prop_assert_eq!(p1.clone(), p2);
        prop_assert_eq!(
            p1.tolerated_divergence_count() + p1.actionable_divergence_count(),
            p1.divergence.len()
        );
    }

    #[test]
    fn plan_exchange_retires_local_content_on_remote_tombstone_and_reports_mismatch(
        id_tomb in "[a-m]{1,5}",
        id_conf in "[n-z]{1,5}",
        dig_a in "[0-7]{4}",
        dig_b in "[8-9a-f]{4}",
    ) {
        let cfg = SyncScopeConfig::new("s1", "d1").with_capacity(16);
        let policy = full_policy("s1");
        let gate = GateEvidence::all_pass();

        let local = vec![
            ScopedRecord::live(id_tomb.clone(), "s1", "d1", "live-digest", 10),
            ScopedRecord::live(id_conf.clone(), "s1", "d1", dig_a, 10),
        ];
        let remote = vec![
            ScopedRecord::tombstone(id_tomb.clone(), "s1", "d1", 20),
            ScopedRecord::live(id_conf.clone(), "s1", "d1", dig_b, 10),
        ];

        let plan = plan_exchange(&cfg, &local, &remote, Some(&policy), &gate, 30);
        prop_assert!(plan.retire_local.contains(&id_tomb));
        // Current B08 contract (`plan_exchange`, b08_sync_scope.rs): when
        // BOTH sides hold the id (local live, remote tombstone) the plan
        // only retires the local content (+ DeletedByPolicy divergence);
        // `pull_tombstones` is reserved for a remote tombstone whose id
        // the local side does not hold at all.
        prop_assert!(!plan.pull_tombstones.contains(&id_tomb));
        prop_assert!(!plan.push_content.contains(&id_tomb));
        prop_assert!(plan.divergence.iter().any(|d| d.record_id == id_conf && d.kind == DivergenceKind::ContentMismatch));
        prop_assert!(plan.actionable_divergence_count() >= 1);
        prop_assert!(!plan.converged());
    }
}

#[test]
fn object_kind_and_divergence_kind_labels_are_non_empty() {
    assert_eq!(ObjectKind::Content.as_str(), "content");
    assert_eq!(ObjectKind::Tombstone.as_str(), "tombstone");
    assert!(DivergenceKind::HeldAtCapacity.is_tolerated());
    assert!(!DivergenceKind::ContentMismatch.is_tolerated());
    assert!(!DivergenceKind::ContentMismatch.to_string().is_empty());
}
