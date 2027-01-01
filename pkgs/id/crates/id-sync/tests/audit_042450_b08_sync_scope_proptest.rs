//! Property-based tests for `federation::slices::b08_sync_scope` exclusion precedence,
//! crossing verdicts, capacity allocation, and deterministic exchange planning.
//!
//! Run 168 audit batch (`id-sync-audit-042450-b08-sync-scope-v1`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::federation::slices::b08_sync_scope::{
    Crossing, DivergenceKind, Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, Withhold,
    crossing, exclusion, plan_exchange, within_capacity,
};
use id_sync::federation::slices::b31_peer_classes::{
    Direction, GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn id_strategy() -> impl Strategy<Value = String> {
    "rec-[a-z0-9]{1,8}"
}

fn digest_strategy() -> impl Strategy<Value = String> {
    "sha-[a-f0-9]{4,12}"
}

fn trusted_policy(scope: &str) -> PeerPolicy {
    PeerPolicy {
        peer_id: "peer-internal".to_owned(),
        class: PeerClass::FullyTrusted,
        operations: BTreeSet::from([Operation::SendData, Operation::AcceptData]),
        relay_granted: false,
        scope: scope.to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

proptest! {
    #[test]
    fn prop_exclusion_precedence_order_and_tombstone_content_distinction(
        rec_id in id_strategy(),
        admitted_at in 0u64..1_000,
        window in 10u64..500,
    ) {
        let config = SyncScopeConfig::new("scope-a", "tenant-a").with_retention(window);
        let now_expired = admitted_at + window;
        let now_fresh = admitted_at + window - 1;

        // Multiple violations: OutsideScope wins over TenantBoundary, NotAuthorized, DeletedByPolicy, ExpiredRetention
        let all_bad = ScopedRecord {
            record_id: rec_id.clone(),
            scope: "scope-b".to_owned(),
            trust_domain: "tenant-b".to_owned(),
            authorized: false,
            admitted_at,
            expires_at: Some(admitted_at),
            digest: None,
        };
        prop_assert_eq!(
            exclusion(&all_bad, ObjectKind::Content, &config, now_expired),
            Some(Exclusion::OutsideScope)
        );

        // Fix scope -> TenantBoundary wins
        let mut tenant_bad = all_bad;
        tenant_bad.scope = "scope-a".to_owned();
        prop_assert_eq!(
            exclusion(&tenant_bad, ObjectKind::Content, &config, now_expired),
            Some(Exclusion::TenantBoundary)
        );

        // Fix tenant -> NotAuthorized wins
        let mut auth_bad = tenant_bad;
        auth_bad.trust_domain = "tenant-a".to_owned();
        prop_assert_eq!(
            exclusion(&auth_bad, ObjectKind::Content, &config, now_expired),
            Some(Exclusion::NotAuthorized)
        );

        // Fix auth -> DeletedByPolicy wins for Content, ExpiredRetention for Tombstone
        let mut tomb = auth_bad;
        tomb.authorized = true;
        prop_assert_eq!(
            exclusion(&tomb, ObjectKind::Content, &config, now_expired),
            Some(Exclusion::DeletedByPolicy)
        );
        prop_assert_eq!(
            exclusion(&tomb, ObjectKind::Tombstone, &config, now_expired),
            Some(Exclusion::ExpiredRetention)
        );

        // Fresh tombstone: excluded as Content, allowed as Tombstone
        tomb.expires_at = None;
        prop_assert_eq!(
            exclusion(&tomb, ObjectKind::Content, &config, now_fresh),
            Some(Exclusion::DeletedByPolicy)
        );
        prop_assert_eq!(
            exclusion(&tomb, ObjectKind::Tombstone, &config, now_fresh),
            None
        );
    }

    #[test]
    fn prop_crossing_requires_gate_evidence_and_allows_fully_trusted(
        rec_id in id_strategy(),
        digest in digest_strategy(),
        admitted_at in 0u64..10_000,
    ) {
        let config = SyncScopeConfig::new("scope-a", "tenant-a");
        let policy = trusted_policy("scope-a");
        let rec = ScopedRecord::live(rec_id, "scope-a", "tenant-a", digest, admitted_at);

        // Valid outbound & inbound with all_pass gate -> Cross
        let out_v = crossing(
            &rec,
            ObjectKind::Content,
            &config,
            Some(&policy),
            Direction::Outbound,
            &GateEvidence::all_pass(),
            admitted_at,
        );
        prop_assert!(out_v.is_cross());
        prop_assert_eq!(out_v.withhold_reason(), None);

        let in_v = crossing(
            &rec,
            ObjectKind::Content,
            &config,
            Some(&policy),
            Direction::Inbound,
            &GateEvidence::all_pass(),
            admitted_at,
        );
        prop_assert!(in_v.is_cross());

        // Missing policy -> Withhold::PeerDenied
        let no_pol = crossing(
            &rec,
            ObjectKind::Content,
            &config,
            None,
            Direction::Inbound,
            &GateEvidence::all_pass(),
            admitted_at,
        );
        prop_assert!(!no_pol.is_cross());
        prop_assert!(matches!(no_pol, Crossing::Withhold(Withhold::PeerDenied(_))));

        // Failed gate on inbound -> Withhold::PeerDenied even for FullyTrusted
        let bad_gate = GateEvidence {
            signature_valid: false,
            signer_authorized: true,
            semantically_valid: true,
            scope_authorized: true,
        };
        let denied = crossing(
            &rec,
            ObjectKind::Content,
            &config,
            Some(&policy),
            Direction::Inbound,
            &bad_gate,
            admitted_at,
        );
        prop_assert!(!denied.is_cross());
        prop_assert!(matches!(denied, Crossing::Withhold(Withhold::PeerDenied(_))));
    }

    #[test]
    fn prop_within_capacity_bounds_kept_and_orders_oldest_first_deterministically(
        cap in 0usize..8,
        entries in prop::collection::vec((id_strategy(), digest_strategy(), 0u64..500, any::<bool>()), 0..16),
    ) {
        let config = SyncScopeConfig::new("scope-a", "tenant-a").with_capacity(cap);
        let records: Vec<ScopedRecord> = entries
            .into_iter()
            .map(|(id, dig, ts, is_tomb)| {
                if is_tomb {
                    ScopedRecord::tombstone(id, "scope-a", "tenant-a", ts)
                } else {
                    ScopedRecord::live(id, "scope-a", "tenant-a", dig, ts)
                }
            })
            .collect();

        let (kept, held_back) = within_capacity(&records, &config, 1_000);
        prop_assert!(kept.len() <= cap);

        // Kept records are sorted by (admitted_at, record_id) and contain no tombstones
        for w in kept.windows(2) {
            let ord = w[0]
                .admitted_at
                .cmp(&w[1].admitted_at)
                .then_with(|| w[0].record_id.cmp(&w[1].record_id));
            prop_assert!(ord.is_le());
        }
        prop_assert!(kept.iter().all(|r| !r.is_tombstone()));

        // Count unique first-occurrence live records
        let mut seen = BTreeSet::new();
        let mut eligible_live = 0usize;
        for r in &records {
            if seen.insert(r.record_id.as_str()) && !r.is_tombstone() {
                eligible_live += 1;
            }
        }
        prop_assert_eq!(kept.len() + held_back.len(), eligible_live);
    }

    #[test]
    fn prop_plan_exchange_identical_snapshots_converged_and_sorted(
        entries in prop::collection::vec((id_strategy(), digest_strategy(), 0u64..500), 0..12),
    ) {
        let config = SyncScopeConfig::new("scope-a", "tenant-a").with_capacity(32);
        let policy = trusted_policy("scope-a");
        let records: Vec<ScopedRecord> = entries
            .into_iter()
            .map(|(id, dig, ts)| ScopedRecord::live(id, "scope-a", "tenant-a", dig, ts))
            .collect();

        let plan = plan_exchange(
            &config,
            &records,
            &records,
            Some(&policy),
            &GateEvidence::all_pass(),
            1_000,
        );
        prop_assert!(plan.is_empty());
        prop_assert!(!plan.has_pending_transfer());
        prop_assert!(plan.converged());
        prop_assert_eq!(plan.pending_transfer_count(), 0);
        prop_assert_eq!(plan.actionable_divergence_count(), 0);
    }

    #[test]
    fn prop_plan_exchange_tombstone_retires_local_and_content_mismatch_unconverged(
        rec_tomb in id_strategy(),
        rec_conflict in id_strategy(),
        dig_a in digest_strategy(),
        dig_b in digest_strategy(),
        ts in 0u64..1_000,
    ) {
        prop_assume!(rec_tomb != rec_conflict);
        prop_assume!(dig_a != dig_b);

        let config = SyncScopeConfig::new("scope-a", "tenant-a").with_capacity(16);
        let policy = trusted_policy("scope-a");
        let gate = GateEvidence::all_pass();

        // 1. Remote tombstone retires local live record; never pushes content
        let local_live = vec![ScopedRecord::live(rec_tomb.clone(), "scope-a", "tenant-a", dig_a.clone(), ts)];
        let remote_tomb = vec![ScopedRecord::tombstone(rec_tomb.clone(), "scope-a", "tenant-a", ts)];
        let tomb_plan = plan_exchange(&config, &local_live, &remote_tomb, Some(&policy), &gate, ts);
        prop_assert_eq!(&tomb_plan.retire_local, &vec![rec_tomb.clone()]);
        prop_assert!(tomb_plan.push_content.is_empty());
        prop_assert!(tomb_plan.divergence.iter().any(|d| d.record_id == rec_tomb && d.kind == DivergenceKind::DeletedByPolicy));
        prop_assert!(!tomb_plan.converged());

        // 2. Same id, different digests in-scope -> ContentMismatch (unconverged, no transfers)
        let local_c = vec![ScopedRecord::live(rec_conflict.clone(), "scope-a", "tenant-a", dig_a.clone(), ts)];
        let remote_c = vec![ScopedRecord::live(rec_conflict.clone(), "scope-a", "tenant-a", dig_b.clone(), ts)];
        let conflict_plan = plan_exchange(&config, &local_c, &remote_c, Some(&policy), &gate, ts);
        prop_assert_eq!(conflict_plan.pending_transfer_count(), 0);
        prop_assert_eq!(conflict_plan.actionable_divergence_count(), 1);
        prop_assert!(!conflict_plan.converged());
        prop_assert!(conflict_plan.divergence.iter().any(|d| d.record_id == rec_conflict && d.kind == DivergenceKind::ContentMismatch));

        // 3. Same id, different digests out-of-scope -> tolerated OutsideScope (converged)
        let local_out = vec![ScopedRecord::live(rec_conflict.clone(), "other-scope", "tenant-a", dig_a, ts)];
        let remote_out = vec![ScopedRecord::live(rec_conflict.clone(), "scope-a", "tenant-a", dig_b, ts)];
        let out_plan = plan_exchange(&config, &local_out, &remote_out, Some(&policy), &gate, ts);
        prop_assert!(out_plan.converged());
        prop_assert_eq!(out_plan.tolerated_divergence_count(), 1);
        prop_assert!(out_plan.divergence.iter().any(|d| d.record_id == rec_conflict && d.kind == DivergenceKind::OutsideScope));
    }
}
