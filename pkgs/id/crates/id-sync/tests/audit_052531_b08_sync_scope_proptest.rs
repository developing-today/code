#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::federation::slices::b08_sync_scope`] (Run 121).
//!
//! Covers `exclusion` precedence and retention boundary semantics, `crossing`
//! bounds-before-policy ordering and gate enforcement, `within_capacity`
//! determinism/deduplication/tombstone exemption, and `plan_exchange`
//! convergence, capacity allocation, conflict detection, and cross-boundary
//! tombstone isolation invariants.
//!
//! Refs #10209, #9106.

use std::collections::BTreeSet;

use id_sync::federation::slices::b08_sync_scope::{
    Crossing, DivergenceKind, Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, Withhold,
    crossing, exclusion, plan_exchange, within_capacity,
};
use id_sync::federation::slices::b31_peer_classes::{
    Direction, GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn full_policy(scope: &str) -> PeerPolicy {
    let mut operations = BTreeSet::new();
    operations.insert(Operation::SendData);
    operations.insert(Operation::AcceptData);
    PeerPolicy {
        peer_id: "peer-internal".to_string(),
        class: PeerClass::FullyTrusted,
        operations,
        relay_granted: false,
        scope: scope.to_string(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

fn build_record(
    idx: u8,
    in_scope: bool,
    in_tenant: bool,
    authorized: bool,
    tombstone: bool,
    admitted_at: u64,
    digest_tag: u8,
) -> ScopedRecord {
    let scope = if in_scope { "scope/a" } else { "scope/other" };
    let tenant = if in_tenant {
        "tenant/a"
    } else {
        "tenant/other"
    };
    let id = format!("rec-{idx:02}");
    let mut rec = if tombstone {
        ScopedRecord::tombstone(id, scope, tenant, admitted_at)
    } else {
        ScopedRecord::live(
            id,
            scope,
            tenant,
            format!("sha256:{digest_tag:02x}"),
            admitted_at,
        )
    };
    rec.authorized = authorized;
    rec
}

proptest! {
    #[test]
    fn exclusion_precedence_and_retention_boundaries_hold(
        in_scope in any::<bool>(),
        in_tenant in any::<bool>(),
        authorized in any::<bool>(),
        tombstone in any::<bool>(),
        want_tombstone in any::<bool>(),
        admitted_at in 0u64..10_000,
        window in 1u64..1_000,
        age_delta in 0u64..2_000,
    ) {
        let config = SyncScopeConfig::new("scope/a", "tenant/a").with_retention(window);
        let now = admitted_at.saturating_add(age_delta);
        let rec = build_record(1, in_scope, in_tenant, authorized, tombstone, admitted_at, 7);
        let object = if want_tombstone {
            ObjectKind::Tombstone
        } else {
            ObjectKind::Content
        };

        let expected = if !in_scope {
            Some(Exclusion::OutsideScope)
        } else if !in_tenant {
            Some(Exclusion::TenantBoundary)
        } else if !authorized {
            Some(Exclusion::NotAuthorized)
        } else if object == ObjectKind::Content && tombstone {
            Some(Exclusion::DeletedByPolicy)
        } else if age_delta >= window {
            Some(Exclusion::ExpiredRetention)
        } else {
            None
        };

        let got = exclusion(&rec, object, &config, now);
        prop_assert_eq!(got, expected);
        prop_assert!(!object.as_str().is_empty());
        if let Some(ex) = got {
            prop_assert!(!ex.as_str().is_empty());
            prop_assert!(!ex.divergence_kind().as_str().is_empty());
        }

        // Exact boundary check for config.expired: at window - 1 still retained; at window expired.
        let fresh_rec = ScopedRecord::live("r-edge", "scope/a", "tenant/a", "d1", admitted_at);
        prop_assert!(!config.expired(&fresh_rec, admitted_at + window - 1));
        prop_assert!(config.expired(&fresh_rec, admitted_at + window));

        // Blank scope or trust domain excludes every record in fixed order.
        let blank_scope = SyncScopeConfig::new("   ", "tenant/a");
        prop_assert_eq!(
            exclusion(&fresh_rec, ObjectKind::Content, &blank_scope, admitted_at),
            Some(Exclusion::OutsideScope)
        );
        let blank_tenant = SyncScopeConfig::new("scope/a", "   ");
        prop_assert_eq!(
            exclusion(&fresh_rec, ObjectKind::Content, &blank_tenant, admitted_at),
            Some(Exclusion::TenantBoundary)
        );
    }

    #[test]
    fn crossing_evaluates_bounds_before_peer_policy_and_gate(
        in_scope in any::<bool>(),
        authorized in any::<bool>(),
        sig_ok in any::<bool>(),
        signer_ok in any::<bool>(),
        sem_ok in any::<bool>(),
        scope_ok in any::<bool>(),
        inbound in any::<bool>(),
        has_policy in any::<bool>(),
    ) {
        let config = SyncScopeConfig::new("scope/a", "tenant/a");
        let rec = build_record(2, in_scope, true, authorized, false, 10, 3);
        let policy = full_policy("scope/a");
        let policy_opt = if has_policy { Some(&policy) } else { None };
        let direction = if inbound {
            Direction::Inbound
        } else {
            Direction::Outbound
        };
        let gate = GateEvidence {
            signature_valid: sig_ok,
            signer_authorized: signer_ok,
            semantically_valid: sem_ok,
            scope_authorized: scope_ok,
        };

        let verdict = crossing(
            &rec,
            ObjectKind::Content,
            &config,
            policy_opt,
            direction,
            &gate,
            20,
        );

        if let Some(ex) = exclusion(&rec, ObjectKind::Content, &config, 20) {
            prop_assert_eq!(verdict, Crossing::Withhold(Withhold::Excluded(ex)));
            prop_assert!(!verdict.is_cross());
            prop_assert_eq!(verdict.withhold_reason(), Some(Withhold::Excluded(ex)));
        } else if !has_policy {
            prop_assert!(matches!(verdict, Crossing::Withhold(Withhold::PeerDenied(_))));
            prop_assert!(!verdict.is_cross());
        } else if inbound {
            prop_assert_eq!(verdict.is_cross(), gate.passed());
        } else {
            prop_assert_eq!(verdict, Crossing::Cross);
            prop_assert!(verdict.withhold_reason().is_none());
        }
    }

    #[test]
    fn within_capacity_orders_oldest_first_skips_tombstones_and_deduplicates(
        entries in prop::collection::vec(
            (0u8..10, any::<bool>(), any::<bool>(), any::<bool>(), 0u64..100),
            0..=16,
        ),
        capacity in 0usize..=6,
    ) {
        let config = SyncScopeConfig::new("scope/a", "tenant/a").with_capacity(capacity);
        let records: Vec<ScopedRecord> = entries
            .into_iter()
            .map(|(idx, in_scope, authorized, tombstone, admitted_at)| {
                build_record(idx, in_scope, true, authorized, tombstone, admitted_at, idx)
            })
            .collect();

        let (kept, held_back) = within_capacity(&records, &config, 50);
        prop_assert!(kept.len() <= capacity);

        let mut seen = BTreeSet::new();
        for rec in &kept {
            prop_assert!(!rec.is_tombstone());
            prop_assert!(exclusion(rec, ObjectKind::Content, &config, 50).is_none());
            prop_assert!(seen.insert(rec.record_id.as_str()));
        }
        for pair in kept.windows(2) {
            let a = (pair[0].admitted_at, pair[0].record_id.as_str());
            let b = (pair[1].admitted_at, pair[1].record_id.as_str());
            prop_assert!(a < b);
        }
        for id in &held_back {
            prop_assert!(seen.insert(id.as_str()));
        }
        if !held_back.is_empty() {
            prop_assert_eq!(kept.len(), capacity);
        }
    }

    #[test]
    fn plan_exchange_invariants_convergence_capacity_and_boundary_isolation(
        local_specs in prop::collection::vec(
            (0u8..8, any::<bool>(), any::<bool>(), any::<bool>(), 0u64..50, 0u8..3),
            0..=10,
        ),
        remote_specs in prop::collection::vec(
            (0u8..8, any::<bool>(), any::<bool>(), any::<bool>(), 0u64..50, 0u8..3),
            0..=10,
        ),
        capacity in 0usize..=6,
    ) {
        let config = SyncScopeConfig::new("scope/a", "tenant/a").with_capacity(capacity);
        let policy = full_policy("scope/a");
        let gate = GateEvidence::all_pass();
        let now = 60;

        let local: Vec<ScopedRecord> = local_specs
            .into_iter()
            .map(|(id, in_scope, in_tenant, tomb, adm, dig)| {
                build_record(id, in_scope, in_tenant, true, tomb, adm, dig)
            })
            .collect();
        let remote: Vec<ScopedRecord> = remote_specs
            .into_iter()
            .map(|(id, in_scope, in_tenant, tomb, adm, dig)| {
                build_record(id, in_scope, in_tenant, true, tomb, adm, dig)
            })
            .collect();

        let plan = plan_exchange(&config, &local, &remote, Some(&policy), &gate, now);

        // Every output vector is strictly sorted and duplicate-free.
        for vec in [
            &plan.push_content,
            &plan.push_tombstones,
            &plan.pull_content,
            &plan.pull_tombstones,
            &plan.retire_local,
        ] {
            for pair in vec.windows(2) {
                prop_assert!(pair[0] < pair[1]);
            }
        }

        // Accounting invariants.
        let expected_pending = plan.push_content.len()
            + plan.push_tombstones.len()
            + plan.pull_content.len()
            + plan.pull_tombstones.len()
            + plan.retire_local.len();
        prop_assert_eq!(plan.pending_transfer_count(), expected_pending);
        prop_assert_eq!(plan.is_empty(), expected_pending == 0);
        prop_assert_eq!(plan.has_pending_transfer(), expected_pending > 0);
        prop_assert_eq!(
            plan.tolerated_divergence_count() + plan.actionable_divergence_count(),
            plan.divergence.len()
        );
        prop_assert_eq!(
            plan.converged(),
            !plan.has_pending_transfer() && plan.actionable_divergence_count() == 0
        );

        // Capacity bounds respected on both push and pull.
        let remote_room = capacity.saturating_sub(within_capacity(&remote, &config, now).0.len());
        let local_room = capacity.saturating_sub(within_capacity(&local, &config, now).0.len());
        prop_assert!(plan.push_content.len() <= remote_room);
        prop_assert!(plan.pull_content.len() <= local_room);

        // Identical snapshots always produce an empty, converged plan.
        let same_plan = plan_exchange(&config, &local, &local, Some(&policy), &gate, now);
        prop_assert!(same_plan.is_empty());
        prop_assert!(same_plan.converged());

        // Scoped remote tombstone must never retire a cross-tenant local record with the same id.
        let foreign_local = vec![ScopedRecord::live("shared-id", "scope/a", "tenant/other", "d1", 1)];
        let scoped_tomb = vec![ScopedRecord::tombstone("shared-id", "scope/a", "tenant/a", 2)];
        let iso = plan_exchange(&config, &foreign_local, &scoped_tomb, Some(&policy), &gate, now);
        prop_assert!(iso.retire_local.is_empty());
        prop_assert!(
            iso.divergence
                .iter()
                .any(|d| d.record_id == "shared-id" && d.kind == DivergenceKind::TenantBoundary)
        );
        prop_assert!(iso.converged());

        // In-scope live content mismatch is detected, never auto-resolved.
        let c_local = vec![ScopedRecord::live("conflict-id", "scope/a", "tenant/a", "d-left", 1)];
        let c_remote = vec![ScopedRecord::live("conflict-id", "scope/a", "tenant/a", "d-right", 1)];
        let conflict = plan_exchange(&config, &c_local, &c_remote, Some(&policy), &gate, now);
        prop_assert!(conflict.is_empty());
        prop_assert!(!conflict.converged());
        prop_assert!(
            conflict
                .divergence
                .iter()
                .any(|d| d.record_id == "conflict-id" && d.kind == DivergenceKind::ContentMismatch)
        );
    }
}
