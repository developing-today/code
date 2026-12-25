//! Run 53 cross-module property tests for `federation::slices::b08_sync_scope`
//! and `federation::slices::b07_conflict_report` (Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_sync::federation::slices::b07_conflict_report::{
    VersionHeader, conflict_key,
};
use id_sync::federation::slices::b08_sync_scope::{
    Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, exclusion, within_capacity,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn b08_exclusion_precedence_and_capacity_partition(
        scope_match in any::<bool>(),
        domain_match in any::<bool>(),
        authorized in any::<bool>(),
        is_tombstone in any::<bool>(),
        obj_is_content in any::<bool>(),
        expired in any::<bool>(),
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "domain-1").with_retention(100);
        let scope = if scope_match { "scope-a" } else { "scope-b" };
        let domain = if domain_match { "domain-1" } else { "domain-2" };
        let admitted_at = 1_000u64;
        let now = if expired { 1_100u64 } else { 1_050u64 };

        let mut rec = if is_tombstone {
            ScopedRecord::tombstone("rec-1", scope, domain, admitted_at)
        } else {
            ScopedRecord::live("rec-1", scope, domain, "deadbeef", admitted_at)
        };
        rec.authorized = authorized;

        let kind = if obj_is_content { ObjectKind::Content } else { ObjectKind::Tombstone };
        let res = exclusion(&rec, kind, &cfg, now);

        let expected = if !scope_match {
            Some(Exclusion::OutsideScope)
        } else if !domain_match {
            Some(Exclusion::TenantBoundary)
        } else if !authorized {
            Some(Exclusion::NotAuthorized)
        } else if obj_is_content && is_tombstone {
            Some(Exclusion::DeletedByPolicy)
        } else if expired {
            Some(Exclusion::ExpiredRetention)
        } else {
            None
        };
        prop_assert_eq!(res, expected);
    }

    #[test]
    fn b08_within_capacity_respects_bound_and_excludes_tombstones(
        live_times in prop::collection::vec(100u64..500u64, 0..=12),
        tomb_count in 0usize..=4usize,
        cap in 0usize..=10usize,
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "domain-1").with_capacity(cap);
        let mut records = Vec::new();
        for (i, t) in live_times.iter().enumerate() {
            records.push(ScopedRecord::live(
                format!("live-{i:02}"),
                "scope-a",
                "domain-1",
                format!("dig-{i}"),
                *t,
            ));
        }
        for i in 0..tomb_count {
            records.push(ScopedRecord::tombstone(
                format!("tomb-{i:02}"),
                "scope-a",
                "domain-1",
                150,
            ));
        }

        let (kept, held_back) = within_capacity(&records, &cfg, 600);
        prop_assert!(kept.len() <= cap);
        prop_assert_eq!(kept.len() + held_back.len(), live_times.len());
        prop_assert!(kept.iter().all(|r| !r.is_tombstone()));
        // Kept records are ordered by (admitted_at, record_id).
        for pair in kept.windows(2) {
            prop_assert!(
                (pair[0].admitted_at, pair[0].record_id.as_str())
                    <= (pair[1].admitted_at, pair[1].record_id.as_str())
            );
        }
    }

    #[test]
    fn b07_version_header_roundtrip_dedups_sorts_parents_and_rejects_truncation(
        object_id in any::<[u8; 32]>(),
        resolves in prop::option::of(any::<[u8; 32]>()),
        parents in prop::collection::vec(any::<[u8; 32]>(), 0..=6),
        body in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        let decoded = VersionHeader::decode(&encoded).expect("canonical header decodes");

        let expected_parents: Vec<[u8; 32]> = parents
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        prop_assert_eq!(decoded.object_id, object_id);
        prop_assert_eq!(decoded.resolves, resolves);
        prop_assert_eq!(decoded.parents, expected_parents);
        prop_assert_eq!(decoded.body.clone(), body);

        // Truncating before the body fails closed.
        let header_only_len = encoded.len() - decoded.body.len();
        if header_only_len > 0 {
            prop_assert!(VersionHeader::decode(&encoded[..header_only_len - 1]).is_none());
        }
    }

    #[test]
    fn b07_conflict_key_is_set_invariant(
        versions in prop::collection::vec(any::<[u8; 32]>(), 1..=6),
    ) {
        let k1 = conflict_key(&versions);
        let mut rev = versions.clone();
        rev.reverse();
        let k2 = conflict_key(&rev);
        prop_assert_eq!(k1, k2);

        // Duplicating an existing version does not change conflict_key.
        let mut dup = versions;
        dup.push(dup[0]);
        prop_assert_eq!(conflict_key(&dup), k1);
    }
}
