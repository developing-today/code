//! Property-based tests for `federation::slices::b08_sync_scope`.

use std::collections::BTreeSet;

use id_sync::federation::slices::b08_sync_scope::{
    DivergenceKind, Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, exclusion, plan_exchange,
    within_capacity,
};
use id_sync::federation::slices::b31_peer_classes::{
    GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn full_trust_policy(scope: &str) -> PeerPolicy {
    let mut operations = BTreeSet::new();
    operations.insert(Operation::SendData);
    operations.insert(Operation::AcceptData);
    PeerPolicy {
        peer_id: String::from("peer-trusted"),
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
    fn exclusion_precedence_and_tombstone_semantics(
        scope_matches in any::<bool>(),
        domain_matches in any::<bool>(),
        authorized in any::<bool>(),
        is_tombstone in any::<bool>(),
        expired in any::<bool>(),
        object_is_content in any::<bool>(),
        admitted_at in 0u64..10_000u64,
        retention in 1u64..5_000u64,
    ) {
        let cfg = SyncScopeConfig::new("scope-alpha", "tenant-a").with_retention(retention);
        let rec_scope = if scope_matches { "scope-alpha" } else { "scope-beta" };
        let rec_domain = if domain_matches { "tenant-a" } else { "tenant-b" };
        let mut record = if is_tombstone {
            ScopedRecord::tombstone("rec-1", rec_scope, rec_domain, admitted_at)
        } else {
            ScopedRecord::live("rec-1", rec_scope, rec_domain, "sha256:abc", admitted_at)
        };
        record.authorized = authorized;

        let now = if expired {
            admitted_at.saturating_add(retention)
        } else {
            admitted_at.saturating_add(retention - 1)
        };
        let object = if object_is_content {
            ObjectKind::Content
        } else {
            ObjectKind::Tombstone
        };

        let expected = if !scope_matches {
            Some(Exclusion::OutsideScope)
        } else if !domain_matches {
            Some(Exclusion::TenantBoundary)
        } else if !authorized {
            Some(Exclusion::NotAuthorized)
        } else if object_is_content && is_tombstone {
            Some(Exclusion::DeletedByPolicy)
        } else if expired {
            Some(Exclusion::ExpiredRetention)
        } else {
            None
        };

        let actual = exclusion(&record, object, &cfg, now);
        prop_assert_eq!(actual, expected);
    }

    #[test]
    fn within_capacity_selects_oldest_live_and_breaks_ties_by_record_id(
        entries in prop::collection::vec((0u64..50u64, 0u16..200u16, any::<bool>()), 1..25),
        capacity in 0usize..15usize,
    ) {
        let cfg = SyncScopeConfig::new("scope-cap", "tenant-cap").with_capacity(capacity);
        let mut records = Vec::with_capacity(entries.len());
        for (idx, (admitted_at, id_num, is_tombstone)) in entries.into_iter().enumerate() {
            let record_id = format!("rec-{id_num:03}-{idx:02}");
            let rec = if is_tombstone {
                ScopedRecord::tombstone(record_id, "scope-cap", "tenant-cap", admitted_at)
            } else {
                ScopedRecord::live(record_id, "scope-cap", "tenant-cap", "dig-v1", admitted_at)
            };
            records.push(rec);
        }

        let live_count = records.iter().filter(|r| !r.is_tombstone()).count();
        let (kept, held_back) = within_capacity(&records, &cfg, 100);

        prop_assert_eq!(kept.len(), live_count.min(capacity));
        prop_assert_eq!(kept.len() + held_back.len(), live_count);

        for pair in kept.windows(2) {
            let ordering = pair[0]
                .admitted_at
                .cmp(&pair[1].admitted_at)
                .then_with(|| pair[0].record_id.cmp(&pair[1].record_id));
            prop_assert!(ordering.is_le());
        }

        let kept_ids: BTreeSet<&str> = kept.iter().map(|r| r.record_id.as_str()).collect();
        for id in &held_back {
            prop_assert!(!kept_ids.contains(id.as_str()));
        }
    }

    #[test]
    fn plan_exchange_tracks_transfers_retirements_and_divergence_conservation(
        local_only_count in 0usize..6usize,
        remote_only_count in 0usize..6usize,
        shared_same_count in 0usize..4usize,
        shared_mismatch_count in 0usize..4usize,
        remote_tombstone_count in 0usize..4usize,
        unauth_local_count in 0usize..3usize,
    ) {
        let cfg = SyncScopeConfig::new("scope-ex", "tenant-ex").with_capacity(64);
        let policy = full_trust_policy("scope-ex");
        let gate = GateEvidence::all_pass();

        let mut local = Vec::new();
        let mut remote = Vec::new();

        for i in 0..local_only_count {
            local.push(ScopedRecord::live(
                format!("lo-{i:02}"),
                "scope-ex",
                "tenant-ex",
                "dig-local",
                10 + i as u64,
            ));
        }
        for i in 0..remote_only_count {
            remote.push(ScopedRecord::live(
                format!("ro-{i:02}"),
                "scope-ex",
                "tenant-ex",
                "dig-remote",
                10 + i as u64,
            ));
        }
        for i in 0..shared_same_count {
            let id = format!("eq-{i:02}");
            local.push(ScopedRecord::live(id.clone(), "scope-ex", "tenant-ex", "dig-same", 5));
            remote.push(ScopedRecord::live(id, "scope-ex", "tenant-ex", "dig-same", 5));
        }
        for i in 0..shared_mismatch_count {
            let id = format!("mm-{i:02}");
            local.push(ScopedRecord::live(id.clone(), "scope-ex", "tenant-ex", "dig-a", 5));
            remote.push(ScopedRecord::live(id, "scope-ex", "tenant-ex", "dig-b", 5));
        }
        for i in 0..remote_tombstone_count {
            let id = format!("rt-{i:02}");
            local.push(ScopedRecord::live(id.clone(), "scope-ex", "tenant-ex", "dig-old", 5));
            remote.push(ScopedRecord::tombstone(id, "scope-ex", "tenant-ex", 6));
        }
        for i in 0..unauth_local_count {
            let mut rec = ScopedRecord::live(
                format!("ua-{i:02}"),
                "scope-ex",
                "tenant-ex",
                "dig-unauth",
                10 + i as u64,
            );
            rec.authorized = false;
            local.push(rec);
        }

        let plan = plan_exchange(&cfg, &local, &remote, Some(&policy), &gate, 100);

        prop_assert_eq!(plan.push_content.len(), local_only_count);
        prop_assert_eq!(plan.pull_content.len(), remote_only_count);
        prop_assert_eq!(plan.retire_local.len(), remote_tombstone_count);
        // Remote tombstones over locally-held records retire them; nothing
        // is pulled (pull_tombstones is for tombstones over unheld ids).
        prop_assert_eq!(plan.pull_tombstones.len(), 0);
        prop_assert_eq!(
            plan.pending_transfer_count(),
            local_only_count + remote_only_count + remote_tombstone_count
        );
        // Scheduled transfers also record non-tolerated divergence:
        // MissingRemote for local-only and MissingLocal for remote-only
        // records (b08_sync_scope.rs:767,783; is_tolerated at :443-452
        // excludes both), alongside ContentMismatch and the tombstones'
        // DeletedByPolicy.
        prop_assert_eq!(
            plan.actionable_divergence_count(),
            local_only_count
                + remote_only_count
                + shared_mismatch_count
                + remote_tombstone_count
        );
        prop_assert_eq!(plan.tolerated_divergence_count(), unauth_local_count);

        for div in &plan.divergence {
            if div.record_id.starts_with("mm-") {
                prop_assert_eq!(div.kind, DivergenceKind::ContentMismatch);
                prop_assert!(!div.kind.is_tolerated());
            } else if div.record_id.starts_with("ua-") {
                prop_assert_eq!(div.kind, DivergenceKind::NotAuthorized);
                prop_assert!(div.kind.is_tolerated());
            }
        }

        let expect_converged = local_only_count == 0
            && remote_only_count == 0
            && shared_mismatch_count == 0
            && remote_tombstone_count == 0;
        prop_assert_eq!(plan.converged(), expect_converged);
    }
}
