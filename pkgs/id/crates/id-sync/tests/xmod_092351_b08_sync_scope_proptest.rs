//! Property-based tests for `id_sync::federation::slices::b08_sync_scope`
//! (Refs #10209, #9106, #9110).
//!
//! Covers authorized-bounds exclusion precedence and retention expiry,
//! directional B31 peer-class crossing and universal gate enforcement,
//! deterministic `within_capacity` ordering and deduplication, and
//! `plan_exchange` convergence, capacity allocation, conflict detection,
//! and tenant-isolated tombstone retirement.

use std::collections::BTreeSet;

use id_sync::federation::slices::b08_sync_scope::{
    Crossing, Divergence, DivergenceKind, Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig,
    Withhold, crossing, exclusion, plan_exchange, within_capacity,
};
use id_sync::federation::slices::b31_peer_classes::{
    DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn full_trust_policy(scope: &str) -> PeerPolicy {
    let mut operations = BTreeSet::new();
    operations.insert(Operation::SendData);
    operations.insert(Operation::AcceptData);
    PeerPolicy {
        peer_id: "peer-internal".to_owned(),
        class: PeerClass::FullyTrusted,
        operations,
        relay_granted: false,
        scope: scope.to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

fn gate_strategy() -> impl Strategy<Value = GateEvidence> {
    (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()).prop_map(
        |(signature_valid, signer_authorized, semantically_valid, scope_authorized)| GateEvidence {
            signature_valid,
            signer_authorized,
            semantically_valid,
            scope_authorized,
        },
    )
}

fn object_kind_strategy() -> impl Strategy<Value = ObjectKind> {
    prop_oneof![Just(ObjectKind::Content), Just(ObjectKind::Tombstone)]
}

proptest! {
    #[test]
    fn prop_exclusion_precedence_and_retention_expiry_bounds(
        same_scope in any::<bool>(),
        same_domain in any::<bool>(),
        authorized in any::<bool>(),
        is_tombstone in any::<bool>(),
        object in object_kind_strategy(),
        admitted_at in 0u64..=10_000,
        expires_at in prop::option::of(0u64..=10_000),
        retention in prop::option::of(0u64..=5_000),
        now in 0u64..=12_000,
    ) {
        let mut config = SyncScopeConfig::new("scope-main", "tenant-main");
        if let Some(window) = retention {
            config = config.with_retention(window);
        }

        let record = ScopedRecord {
            record_id: "rec-1".to_owned(),
            scope: if same_scope { "scope-main" } else { "scope-other" }.to_owned(),
            trust_domain: if same_domain { "tenant-main" } else { "tenant-other" }.to_owned(),
            authorized,
            admitted_at,
            expires_at,
            digest: if is_tombstone { None } else { Some("dig-a".to_owned()) },
        };

        let expired = expires_at.is_some_and(|at| now >= at)
            || retention.is_some_and(|window| now.saturating_sub(admitted_at) >= window);
        prop_assert_eq!(config.expired(&record, now), expired);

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

        let actual = exclusion(&record, object, &config, now);
        prop_assert_eq!(actual, expected);

        if let Some(ex) = actual {
            let kind = ex.divergence_kind();
            prop_assert_eq!(kind.is_tolerated(), ex != Exclusion::DeletedByPolicy);
        }
    }

    #[test]
    fn prop_crossing_checks_bounds_before_peer_policy_and_enforces_inbound_gate(
        gate in gate_strategy(),
        now in 0u64..=10_000,
    ) {
        let config = SyncScopeConfig::new("scope-a", "tenant-a");
        let policy = full_trust_policy("scope-a");

        let out_of_scope = ScopedRecord::live("r-out", "scope-b", "tenant-a", "d1", 10);
        prop_assert_eq!(
            crossing(
                &out_of_scope,
                ObjectKind::Content,
                &config,
                Some(&policy),
                Direction::Outbound,
                &gate,
                now,
            ),
            Crossing::Withhold(Withhold::Excluded(Exclusion::OutsideScope))
        );
        prop_assert_eq!(
            crossing(
                &out_of_scope,
                ObjectKind::Content,
                &config,
                None,
                Direction::Inbound,
                &gate,
                now,
            ),
            Crossing::Withhold(Withhold::Excluded(Exclusion::OutsideScope))
        );

        let in_scope = ScopedRecord::live("r-in", "scope-a", "tenant-a", "d1", 10);
        prop_assert_eq!(
            crossing(
                &in_scope,
                ObjectKind::Content,
                &config,
                None,
                Direction::Outbound,
                &gate,
                now,
            ),
            Crossing::Withhold(Withhold::PeerDenied(DenyReason::UnknownPeer))
        );
        prop_assert_eq!(
            crossing(
                &in_scope,
                ObjectKind::Content,
                &config,
                Some(&policy),
                Direction::Outbound,
                &gate,
                now,
            ),
            Crossing::Cross
        );

        let inbound = crossing(
            &in_scope,
            ObjectKind::Content,
            &config,
            Some(&policy),
            Direction::Inbound,
            &gate,
            now,
        );
        if gate.passed() {
            prop_assert!(inbound.is_cross());
            prop_assert_eq!(inbound.withhold_reason(), None);
        } else {
            prop_assert_eq!(
                inbound,
                Crossing::Withhold(Withhold::PeerDenied(DenyReason::GateNotPassed))
            );
        }
    }

    #[test]
    fn prop_within_capacity_deduplicates_excludes_tombstones_and_sorts_oldest_first(
        specs in prop::collection::vec(
            (0u8..12, any::<bool>(), any::<bool>(), 0u64..=500),
            0..=20,
        ),
        capacity in 0usize..=8,
    ) {
        let config = SyncScopeConfig::new("scope-a", "tenant-a").with_capacity(capacity);
        let records: Vec<ScopedRecord> = specs
            .into_iter()
            .map(|(id_num, is_tombstone, same_scope, admitted_at)| {
                let id = format!("rec-{id_num:02}");
                let scope = if same_scope { "scope-a" } else { "scope-other" };
                if is_tombstone {
                    ScopedRecord::tombstone(id, scope, "tenant-a", admitted_at)
                } else {
                    ScopedRecord::live(id, scope, "tenant-a", "dig", admitted_at)
                }
            })
            .collect();

        let (kept, held_back) = within_capacity(&records, &config, 1_000);
        prop_assert!(kept.len() <= capacity);

        // Compute oracle of unique eligible live records (first occurrence wins).
        let mut seen = BTreeSet::new();
        let mut eligible: Vec<(u64, String)> = Vec::new();
        for rec in &records {
            if seen.insert(rec.record_id.as_str())
                && !rec.is_tombstone()
                && exclusion(rec, ObjectKind::Content, &config, 1_000).is_none()
            {
                eligible.push((rec.admitted_at, rec.record_id.clone()));
            }
        }
        eligible.sort();

        prop_assert_eq!(kept.len().saturating_add(held_back.len()), eligible.len());
        let expected_kept: Vec<(u64, String)> = eligible.iter().take(capacity).cloned().collect();
        let actual_kept: Vec<(u64, String)> = kept
            .iter()
            .map(|r| (r.admitted_at, r.record_id.clone()))
            .collect();
        prop_assert_eq!(actual_kept, expected_kept);

        let expected_held: Vec<String> = eligible
            .iter()
            .skip(capacity)
            .map(|(_, id)| id.clone())
            .collect();
        prop_assert_eq!(held_back, expected_held);
    }

    #[test]
    fn prop_plan_exchange_convergence_capacity_and_conflict_detection(
        local_specs in prop::collection::vec((0u8..8, 0u8..3, 0u64..=100), 0..=8),
        remote_specs in prop::collection::vec((0u8..8, 0u8..3, 0u64..=100), 0..=8),
        capacity in 0usize..=6,
    ) {
        let config = SyncScopeConfig::new("scope-a", "tenant-a").with_capacity(capacity);
        let policy = full_trust_policy("scope-a");
        let gate = GateEvidence::all_pass();

        let build = |specs: Vec<(u8, u8, u64)>| -> Vec<ScopedRecord> {
            specs
                .into_iter()
                .map(|(id_num, dig_num, admitted_at)| {
                    ScopedRecord::live(
                        format!("id-{id_num:02}"),
                        "scope-a",
                        "tenant-a",
                        format!("dig-{dig_num}"),
                        admitted_at,
                    )
                })
                .collect()
        };

        let local = build(local_specs);
        let remote = build(remote_specs);

        // Identical snapshots always converge with zero transfers.
        let same_plan = plan_exchange(&config, &local, &local, Some(&policy), &gate, 200);
        prop_assert!(same_plan.is_empty());
        prop_assert!(same_plan.converged());
        prop_assert_eq!(same_plan.pending_transfer_count(), 0);
        prop_assert_eq!(same_plan.actionable_divergence_count(), 0);

        let plan = plan_exchange(&config, &local, &remote, Some(&policy), &gate, 200);
        let local_remaining = capacity.saturating_sub(within_capacity(&local, &config, 200).0.len());
        let remote_remaining = capacity.saturating_sub(within_capacity(&remote, &config, 200).0.len());

        prop_assert!(plan.push_content.len() <= remote_remaining);
        prop_assert!(plan.pull_content.len() <= local_remaining);
        prop_assert_eq!(
            plan.tolerated_divergence_count()
                .saturating_add(plan.actionable_divergence_count()),
            plan.divergence.len()
        );

        // Verify sorted outputs.
        let mut sorted_push = plan.push_content.clone();
        sorted_push.sort();
        prop_assert_eq!(&plan.push_content, &sorted_push);

        let mut sorted_pull = plan.pull_content.clone();
        sorted_pull.sort();
        prop_assert_eq!(&plan.pull_content, &sorted_pull);

        // Content mismatches are never pushed or pulled and prevent convergence.
        for div in &plan.divergence {
            if div.kind == DivergenceKind::ContentMismatch {
                prop_assert!(!plan.push_content.contains(&div.record_id));
                prop_assert!(!plan.pull_content.contains(&div.record_id));
                prop_assert!(!plan.converged());
            }
        }
    }

    #[test]
    fn prop_plan_exchange_tombstone_propagation_retires_in_scope_only(
        rec_num in 0u16..1000,
        admitted_at in 0u64..=1_000,
    ) {
        let record_id = format!("rec-{rec_num}");
        let config = SyncScopeConfig::new("scope-a", "tenant-a");
        let policy = full_trust_policy("scope-a");
        let gate = GateEvidence::all_pass();

        let remote_tombstone = vec![ScopedRecord::tombstone(
            record_id.clone(),
            "scope-a",
            "tenant-a",
            admitted_at,
        )];

        // In-scope local live record is retired and reported as DeletedByPolicy.
        let local_in_scope = vec![ScopedRecord::live(
            record_id.clone(),
            "scope-a",
            "tenant-a",
            "live-dig",
            admitted_at,
        )];
        let plan_retire = plan_exchange(
            &config,
            &local_in_scope,
            &remote_tombstone,
            Some(&policy),
            &gate,
            admitted_at.saturating_add(1),
        );
        prop_assert_eq!(plan_retire.retire_local, vec![record_id.clone()]);
        prop_assert!(plan_retire.push_content.is_empty());
        prop_assert_eq!(
            plan_retire.divergence,
            vec![Divergence {
                record_id: record_id.clone(),
                kind: DivergenceKind::DeletedByPolicy,
            }]
        );

        // Cross-tenant local live record with the same id is never retired.
        let local_other_tenant = vec![ScopedRecord::live(
            record_id.clone(),
            "scope-a",
            "tenant-other",
            "live-dig",
            admitted_at,
        )];
        let plan_isolated = plan_exchange(
            &config,
            &local_other_tenant,
            &remote_tombstone,
            Some(&policy),
            &gate,
            admitted_at.saturating_add(1),
        );
        prop_assert!(plan_isolated.retire_local.is_empty());
        prop_assert!(plan_isolated.converged());
        prop_assert_eq!(
            plan_isolated.divergence,
            vec![Divergence {
                record_id,
                kind: DivergenceKind::TenantBoundary,
            }]
        );

        // Both sides holding tombstones converges with zero transfers.
        let plan_both_tomb = plan_exchange(
            &config,
            &remote_tombstone,
            &remote_tombstone,
            Some(&policy),
            &gate,
            admitted_at.saturating_add(1),
        );
        prop_assert!(plan_both_tomb.is_empty());
        prop_assert!(plan_both_tomb.converged());
    }
}
