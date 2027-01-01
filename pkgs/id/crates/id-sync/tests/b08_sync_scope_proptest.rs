//! Property-based tests for `b08_sync_scope` (Refs #10209, Refs #4406).

use std::collections::BTreeSet;

use id_sync::federation::slices::b08_sync_scope::{
    Crossing, DivergenceKind, Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, Withhold,
    crossing, exclusion, plan_exchange, within_capacity,
};
use id_sync::federation::slices::b31_peer_classes::{
    DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn trusted_policy(scope: &str) -> PeerPolicy {
    let mut operations = BTreeSet::new();
    operations.insert(Operation::SendData);
    operations.insert(Operation::AcceptData);
    PeerPolicy {
        peer_id: String::from("peer-internal"),
        class: PeerClass::FullyTrusted,
        operations,
        relay_granted: false,
        scope: String::from(scope),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

fn id_strat() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::char::range('a', 'z'), 1..=8)
        .prop_map(|chars| chars.into_iter().collect())
}

proptest! {
    #[test]
    fn expired_respects_boundary_and_underflow_safety(
        admitted_at in any::<u64>(),
        now in any::<u64>(),
        window in proptest::option::of(any::<u64>()),
        expires_at in proptest::option::of(any::<u64>()),
    ) {
        let mut cfg = SyncScopeConfig::new("scope-a", "tenant-a");
        if let Some(w) = window {
            cfg = cfg.with_retention(w);
        }
        let mut rec = ScopedRecord::live("r1", "scope-a", "tenant-a", "d1", admitted_at);
        rec.expires_at = expires_at;

        let expected_explicit = expires_at.is_some_and(|at| now >= at);
        let expected_window = window.is_some_and(|w| now.saturating_sub(admitted_at) >= w);
        prop_assert_eq!(cfg.expired(&rec, now), expected_explicit || expected_window);
    }

    #[test]
    fn exclusion_precedence_and_tombstone_allowance(
        same_scope in any::<bool>(),
        same_domain in any::<bool>(),
        authorized in any::<bool>(),
        is_tombstone in any::<bool>(),
        expired in any::<bool>(),
        object_is_content in any::<bool>(),
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "tenant-a").with_retention(100);
        let now = if expired { 200 } else { 50 };
        let scope = if same_scope { "scope-a" } else { "scope-b" };
        let domain = if same_domain { "tenant-a" } else { "tenant-b" };

        let mut rec = if is_tombstone {
            ScopedRecord::tombstone("r1", scope, domain, 10)
        } else {
            ScopedRecord::live("r1", scope, domain, "digest-1", 10)
        };
        rec.authorized = authorized;

        let object = if object_is_content {
            ObjectKind::Content
        } else {
            ObjectKind::Tombstone
        };
        let actual = exclusion(&rec, object, &cfg, now);

        let expected = if !same_scope {
            Some(Exclusion::OutsideScope)
        } else if !same_domain {
            Some(Exclusion::TenantBoundary)
        } else if !authorized {
            Some(Exclusion::NotAuthorized)
        } else if object == ObjectKind::Content && is_tombstone {
            Some(Exclusion::DeletedByPolicy)
        } else if expired {
            Some(Exclusion::ExpiredRetention)
        } else {
            None
        };
        prop_assert_eq!(actual, expected);
    }

    #[test]
    fn crossing_enforces_gate_and_unknown_peer_defaults(
        sig_ok in any::<bool>(),
        signer_ok in any::<bool>(),
        sem_ok in any::<bool>(),
        scope_ok in any::<bool>(),
        is_inbound in any::<bool>(),
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "tenant-a");
        let rec = ScopedRecord::live("r1", "scope-a", "tenant-a", "d1", 10);
        let policy = trusted_policy("scope-a");
        let gate = GateEvidence {
            signature_valid: sig_ok,
            signer_authorized: signer_ok,
            semantically_valid: sem_ok,
            scope_authorized: scope_ok,
        };
        let dir = if is_inbound {
            Direction::Inbound
        } else {
            Direction::Outbound
        };

        let no_policy = crossing(&rec, ObjectKind::Content, &cfg, None, dir, &gate, 20);
        prop_assert_eq!(
            no_policy,
            Crossing::Withhold(Withhold::PeerDenied(DenyReason::UnknownPeer))
        );

        let with_policy = crossing(
            &rec,
            ObjectKind::Content,
            &cfg,
            Some(&policy),
            dir,
            &gate,
            20,
        );
        if is_inbound && !gate.passed() {
            prop_assert_eq!(
                with_policy,
                Crossing::Withhold(Withhold::PeerDenied(DenyReason::GateNotPassed))
            );
        } else {
            prop_assert_eq!(with_policy, Crossing::Cross);
            prop_assert!(with_policy.is_cross());
            prop_assert_eq!(with_policy.withhold_reason(), None);
        }
    }

    #[test]
    fn within_capacity_caps_and_orders_deterministically(
        capacity in 0usize..=8,
        entries in proptest::collection::vec((id_strat(), 0u64..=100, any::<bool>()), 0..=16),
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "tenant-a").with_capacity(capacity);
        let records: Vec<ScopedRecord> = entries
            .into_iter()
            .map(|(id, admitted_at, is_tombstone)| {
                if is_tombstone {
                    ScopedRecord::tombstone(id, "scope-a", "tenant-a", admitted_at)
                } else {
                    ScopedRecord::live(id, "scope-a", "tenant-a", "d", admitted_at)
                }
            })
            .collect();

        let (kept, held_back) = within_capacity(&records, &cfg, 50);
        prop_assert!(kept.len() <= capacity);
        for pair in kept.windows(2) {
            if let [a, b] = pair {
                prop_assert!(
                    (a.admitted_at, a.record_id.as_str()) <= (b.admitted_at, b.record_id.as_str())
                );
            }
        }
        for rec in &kept {
            prop_assert!(!rec.is_tombstone());
        }
        if kept.len() < capacity {
            prop_assert!(held_back.is_empty());
        }
    }

    #[test]
    fn plan_exchange_converges_on_identical_snapshots_and_respects_tombstones_and_capacity(
        capacity in 0usize..=6,
        ids in proptest::collection::btree_set(id_strat(), 0..=10),
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "tenant-a").with_capacity(capacity);
        let policy = trusted_policy("scope-a");
        let gate = GateEvidence::all_pass();

        let snapshot: Vec<ScopedRecord> = ids
            .iter()
            .enumerate()
            .map(|(idx, id)| {
                let ts = u64::try_from(idx).unwrap_or(u64::MAX);
                ScopedRecord::live(id.clone(), "scope-a", "tenant-a", "same-digest", ts)
            })
            .collect();

        let same_plan = plan_exchange(&cfg, &snapshot, &snapshot, Some(&policy), &gate, 100);
        prop_assert!(same_plan.converged());
        prop_assert!(!same_plan.has_pending_transfer());
        prop_assert!(same_plan.is_empty());

        let push_plan = plan_exchange(&cfg, &snapshot, &[], Some(&policy), &gate, 100);
        prop_assert_eq!(push_plan.push_content.len(), snapshot.len().min(capacity));
        let held_count = push_plan
            .divergence
            .iter()
            .filter(|d| d.kind == DivergenceKind::HeldAtCapacity)
            .count();
        prop_assert_eq!(held_count, snapshot.len().saturating_sub(capacity));

        if let Some(first_id) = ids.iter().next() {
            let local_live = vec![ScopedRecord::live(
                first_id.clone(),
                "scope-a",
                "tenant-a",
                "d-local",
                1,
            )];
            let remote_tomb = vec![ScopedRecord::tombstone(
                first_id.clone(),
                "scope-a",
                "tenant-a",
                2,
            )];
            let retire_plan =
                plan_exchange(&cfg, &local_live, &remote_tomb, Some(&policy), &gate, 100);
            prop_assert_eq!(retire_plan.retire_local, vec![first_id.clone()]);
            prop_assert!(retire_plan.push_content.is_empty());
            prop_assert!(retire_plan.pull_content.is_empty());

            let remote_diff = vec![ScopedRecord::live(
                first_id.clone(),
                "scope-a",
                "tenant-a",
                "d-remote",
                2,
            )];
            let conflict_plan =
                plan_exchange(&cfg, &local_live, &remote_diff, Some(&policy), &gate, 100);
            prop_assert!(conflict_plan.push_content.is_empty());
            prop_assert!(conflict_plan.pull_content.is_empty());
            prop_assert!(
                conflict_plan
                    .divergence
                    .iter()
                    .any(|d| d.record_id == *first_id && d.kind == DivergenceKind::ContentMismatch)
            );
        }
    }
}
