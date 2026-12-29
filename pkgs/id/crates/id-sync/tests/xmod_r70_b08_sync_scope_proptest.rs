//! Property-based audit tests for `id_sync::federation::slices::b08_sync_scope`
//! (Run 70, Refs #4406).
//!
//! Covers strict 5-stage `exclusion` precedence (`OutsideScope` ->
//! `TenantBoundary` -> `NotAuthorized` -> `DeletedByPolicy` ->
//! `ExpiredRetention`), tombstone content-vs-tombstone asymmetry,
//! `within_capacity` deterministic ordering and partition invariants, and
//! fail-closed `crossing` behavior.

use std::collections::BTreeSet;

use id_sync::federation::slices::b08_sync_scope::{
    Crossing, Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, Withhold, crossing, exclusion,
    within_capacity,
};
use id_sync::federation::slices::b31_peer_classes::{Direction, GateEvidence};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn prop_exclusion_strict_precedence_and_tombstone_asymmetry(
        admitted_at in 0u64..=1_000u64,
        window in 1u64..=500u64,
        elapsed in 0u64..=1_000u64,
        is_tombstone in any::<bool>(),
    ) {
        let now = admitted_at + elapsed;
        let cfg = SyncScopeConfig::new("scope-a", "tenant-a").with_retention(window);

        let mut rec = if is_tombstone {
            ScopedRecord::tombstone("rec-1", "scope-a", "tenant-a", admitted_at)
        } else {
            ScopedRecord::live("rec-1", "scope-a", "tenant-a", "dig-1", admitted_at)
        };

        // 1. OutsideScope takes precedence over everything else
        let mut wrong_scope = rec.clone();
        wrong_scope.scope = "scope-b".to_owned();
        wrong_scope.trust_domain = "tenant-b".to_owned();
        wrong_scope.authorized = false;
        prop_assert_eq!(
            exclusion(&wrong_scope, ObjectKind::Content, &cfg, now),
            Some(Exclusion::OutsideScope)
        );

        // 2. TenantBoundary precedes NotAuthorized / DeletedByPolicy / ExpiredRetention
        let mut wrong_tenant = rec.clone();
        wrong_tenant.trust_domain = "tenant-b".to_owned();
        wrong_tenant.authorized = false;
        prop_assert_eq!(
            exclusion(&wrong_tenant, ObjectKind::Content, &cfg, now),
            Some(Exclusion::TenantBoundary)
        );

        // 3. NotAuthorized precedes DeletedByPolicy / ExpiredRetention
        let mut unauth = rec.clone();
        unauth.authorized = false;
        prop_assert_eq!(
            exclusion(&unauth, ObjectKind::Content, &cfg, now),
            Some(Exclusion::NotAuthorized)
        );

        // 4 & 5. Tombstone blocks Content with DeletedByPolicy, but Tombstone object is subject only to retention
        if is_tombstone {
            prop_assert_eq!(
                exclusion(&rec, ObjectKind::Content, &cfg, now),
                Some(Exclusion::DeletedByPolicy)
            );
            let tomb_res = exclusion(&rec, ObjectKind::Tombstone, &cfg, now);
            if elapsed >= window {
                prop_assert_eq!(tomb_res, Some(Exclusion::ExpiredRetention));
            } else {
                prop_assert_eq!(tomb_res, None);
            }
        } else {
            let live_res = exclusion(&rec, ObjectKind::Content, &cfg, now);
            if elapsed >= window {
                prop_assert_eq!(live_res, Some(Exclusion::ExpiredRetention));
            } else {
                prop_assert_eq!(live_res, None);
            }
        }

        // Explicit expires_at boundary
        rec.expires_at = Some(now);
        prop_assert!(cfg.expired(&rec, now));
        if !is_tombstone {
            prop_assert_eq!(
                exclusion(&rec, ObjectKind::Content, &cfg, now),
                Some(Exclusion::ExpiredRetention)
            );
        }

        // Fail-closed crossing when policy is None
        let gate = GateEvidence::all_pass();
        let verdict = crossing(
            &wrong_scope,
            ObjectKind::Content,
            &cfg,
            None,
            Direction::Outbound,
            &gate,
            now,
        );
        prop_assert!(!verdict.is_cross());
        prop_assert_eq!(
            verdict,
            Crossing::Withhold(Withhold::Excluded(Exclusion::OutsideScope))
        );
        prop_assert_eq!(
            verdict.withhold_reason(),
            Some(Withhold::Excluded(Exclusion::OutsideScope))
        );
    }

    #[test]
    fn prop_within_capacity_deterministic_ordering_and_partition(
        capacity in 0usize..=12usize,
        entries in proptest::collection::vec((0u8..=15u8, 0u64..=100u64, any::<bool>(), any::<bool>()), 0..=24),
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "tenant-a").with_capacity(capacity);
        let records: Vec<ScopedRecord> = entries
            .into_iter()
            .map(|(id, admitted_at, is_tombstone, in_scope)| {
                let scope = if in_scope { "scope-a" } else { "scope-other" };
                let rid = format!("r-{id:02}");
                if is_tombstone {
                    ScopedRecord::tombstone(rid, scope, "tenant-a", admitted_at)
                } else {
                    ScopedRecord::live(rid, scope, "tenant-a", "dig", admitted_at)
                }
            })
            .collect();

        let (kept, held_back) = within_capacity(&records, &cfg, 50);
        prop_assert!(kept.len() <= capacity);

        // Kept records are sorted by (admitted_at, record_id) and all live & in-scope
        for w in kept.windows(2) {
            prop_assert!((w[0].admitted_at, &w[0].record_id) <= (w[1].admitted_at, &w[1].record_id));
        }
        for r in &kept {
            prop_assert!(!r.is_tombstone());
            prop_assert_eq!(r.scope.as_str(), "scope-a");
        }

        // Kept and held_back IDs are disjoint
        let kept_ids: BTreeSet<&str> = kept.iter().map(|r| r.record_id.as_str()).collect();
        let held_ids: BTreeSet<&str> = held_back.iter().map(String::as_str).collect();
        prop_assert_eq!(kept_ids.len(), kept.len());
        prop_assert_eq!(held_ids.len(), held_back.len());
        prop_assert!(kept_ids.is_disjoint(&held_ids));
    }
}
