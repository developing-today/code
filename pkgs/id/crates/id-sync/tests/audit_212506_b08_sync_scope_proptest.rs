//! Property-based tests for `id_sync::federation::slices::b08_sync_scope`.
//!
//! Covers `exclusion` fixed precedence (`OutsideScope` > `TenantBoundary` >
//! `NotAuthorized` > `DeletedByPolicy` > `ExpiredRetention`), tombstone vs.
//! content rules, retention and expiry boundaries, and `within_capacity`
//! deterministic oldest-first selection and tombstone non-consumption.
//!
//! Refs #10209, #9106.

use id_sync::federation::slices::b08_sync_scope::{
    DEFAULT_CAPACITY, Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, exclusion,
    within_capacity,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `exclusion` enforces the fixed contract precedence order and permits
    /// tombstones to cross as `ObjectKind::Tombstone` while blocking them as
    /// `ObjectKind::Content`.
    #[test]
    fn prop_exclusion_precedence_and_tombstone_policy(
        scope in "[a-z][a-z0-9_-]{1,12}",
        trust_domain in "[a-z][a-z0-9_-]{1,12}",
        admitted_at in 10_u64..1_000_u64,
        retention in 10_u64..200_u64,
    ) {
        let config = SyncScopeConfig::new(scope.clone(), trust_domain.clone())
            .with_retention(retention);
        prop_assert_eq!(config.capacity, DEFAULT_CAPACITY);

        let now = admitted_at + retention - 1;
        let live = ScopedRecord::live("rec-1", scope.clone(), trust_domain.clone(), "sha256:abc", admitted_at);
        prop_assert_eq!(exclusion(&live, ObjectKind::Content, &config, now), None);
        prop_assert_eq!(exclusion(&live, ObjectKind::Tombstone, &config, now), None);

        // At exact retention boundary `admitted_at + retention`, record is expired.
        prop_assert_eq!(
            exclusion(&live, ObjectKind::Content, &config, admitted_at + retention),
            Some(Exclusion::ExpiredRetention)
        );

        // Tombstone is excluded for Content (`DeletedByPolicy`) but allowed for Tombstone.
        let tomb = ScopedRecord::tombstone("rec-2", scope.clone(), trust_domain.clone(), admitted_at);
        prop_assert_eq!(
            exclusion(&tomb, ObjectKind::Content, &config, now),
            Some(Exclusion::DeletedByPolicy)
        );
        prop_assert_eq!(exclusion(&tomb, ObjectKind::Tombstone, &config, now), None);

        // Fixed precedence: OutsideScope > TenantBoundary > NotAuthorized > DeletedByPolicy.
        let mut all_bad = ScopedRecord::tombstone("rec-3", format!("{scope}-other"), format!("{trust_domain}-other"), admitted_at);
        all_bad.authorized = false;
        prop_assert_eq!(
            exclusion(&all_bad, ObjectKind::Content, &config, admitted_at + retention),
            Some(Exclusion::OutsideScope)
        );

        all_bad.scope = scope.clone();
        prop_assert_eq!(
            exclusion(&all_bad, ObjectKind::Content, &config, admitted_at + retention),
            Some(Exclusion::TenantBoundary)
        );

        all_bad.trust_domain = trust_domain;
        prop_assert_eq!(
            exclusion(&all_bad, ObjectKind::Content, &config, admitted_at + retention),
            Some(Exclusion::NotAuthorized)
        );
    }

    /// `within_capacity` selects oldest-admitted live in-bound records first,
    /// breaks ties by `record_id`, ignores tombstones, and places overflow IDs
    /// in `held_back`.
    #[test]
    fn prop_within_capacity_orders_oldest_first_and_ignores_tombstones(
        capacity in 0_usize..=6_usize,
        timestamps in prop::collection::vec(10_u64..100_u64, 1..=10),
    ) {
        let config = SyncScopeConfig::new("shared", "org-a").with_capacity(capacity);
        let mut records: Vec<ScopedRecord> = timestamps
            .iter()
            .enumerate()
            .map(|(i, &ts)| {
                ScopedRecord::live(
                    format!("rec-{i:02}"),
                    "shared",
                    "org-a",
                    format!("digest-{i}"),
                    ts,
                )
            })
            .collect();
        // Add a tombstone that must never consume capacity.
        records.push(ScopedRecord::tombstone("rec-tomb", "shared", "org-a", 1));

        let (kept, held_back) = within_capacity(&records, &config, 200);
        prop_assert!(kept.len() <= capacity);
        prop_assert_eq!(kept.len() + held_back.len(), timestamps.len());
        prop_assert!(kept.iter().all(|r| !r.is_tombstone()));

        for pair in kept.windows(2) {
            let ordering = pair[0]
                .admitted_at
                .cmp(&pair[1].admitted_at)
                .then_with(|| pair[0].record_id.cmp(&pair[1].record_id));
            prop_assert!(ordering.is_le());
        }
    }
}
