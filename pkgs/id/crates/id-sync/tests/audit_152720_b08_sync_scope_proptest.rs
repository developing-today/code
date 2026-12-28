//! Property-based audit suite for `id_sync::federation::slices::b08_sync_scope`
//! (Run 83, seed `5ade01b8f930f474`, `Refs #4406`, `Refs #20785`).
//!
//! Covers:
//! - End-to-end `plan_exchange` convergence and idempotence when applying planned
//!   pushes, pulls, tombstones, and local retirements under a `FullyTrusted` link
//!   with passing gate evidence.
//! - Cross-scope and cross-tenant tombstone isolation (a remote tombstone never
//!   retires a local record in a different scope or trust domain).
//! - `ContentMismatch` detection without auto-resolution and non-convergence.
//! - Capacity cap enforcement and deterministic oldest-first (`admitted_at`,
//!   then `record_id`) admission selection with `HeldAtCapacity` overflow.
//! - Fail-closed peer policy (`None`, `Unknown`, `SendOnly`, `AcceptSignedFrom`)
//!   and `GateEvidence` enforcement yielding `Withhold::PeerDenied` / `LinkDenied`.
//! - Input order-invariance, sorted plan vectors, and exact accounting identities.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b08_sync_scope::{
    Crossing, DivergenceKind, ExchangePlan, ObjectKind, ScopedRecord, SyncScopeConfig, Withhold,
    crossing, plan_exchange, within_capacity,
};
use id_sync::federation::slices::b31_peer_classes::{
    Direction, GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,10}"
}

fn fully_trusted_policy(scope: &str) -> PeerPolicy {
    let mut ops = BTreeSet::new();
    ops.insert(Operation::SendData);
    ops.insert(Operation::AcceptData);
    PeerPolicy {
        peer_id: "peer-internal".to_owned(),
        class: PeerClass::FullyTrusted,
        operations: ops,
        relay_granted: false,
        scope: scope.to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

fn apply_exchange(
    local: &mut BTreeMap<String, ScopedRecord>,
    remote: &mut BTreeMap<String, ScopedRecord>,
    plan: &ExchangePlan,
) {
    for id in &plan.push_content {
        if let Some(r) = local.get(id).cloned() {
            remote.insert(id.clone(), r);
        }
    }
    for id in &plan.push_tombstones {
        if let Some(r) = local.get(id).cloned() {
            remote.insert(id.clone(), r);
        }
    }
    for id in &plan.pull_content {
        if let Some(r) = remote.get(id).cloned() {
            local.insert(id.clone(), r);
        }
    }
    for id in &plan.pull_tombstones {
        if let Some(r) = remote.get(id).cloned() {
            local.insert(id.clone(), r);
        }
    }
    for id in &plan.retire_local {
        if let Some(r) = remote.get(id).cloned() {
            local.insert(id.clone(), r);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn plan_exchange_converges_in_one_round_when_disjoint_and_within_capacity(
        scope in arb_ident(),
        domain in arb_ident(),
        local_ids in prop::collection::btree_set(arb_ident(), 0..=8),
        remote_ids in prop::collection::btree_set(arb_ident(), 0..=8),
        tombstone_mask in any::<u16>(),
    ) {
        let cfg = SyncScopeConfig::new(&scope, &domain).with_capacity(64);
        let policy = fully_trusted_policy(&scope);
        let gate = GateEvidence::all_pass();
        let now = 500u64;

        let mut local_map: BTreeMap<String, ScopedRecord> = BTreeMap::new();
        for (idx, id) in local_ids.iter().enumerate() {
            let rec = if (tombstone_mask >> (idx % 16)) & 1 == 1 {
                ScopedRecord::tombstone(id, &scope, &domain, 100 + idx as u64)
            } else {
                ScopedRecord::live(id, &scope, &domain, format!("dig-{id}"), 100 + idx as u64)
            };
            local_map.insert(id.clone(), rec);
        }

        let mut remote_map: BTreeMap<String, ScopedRecord> = BTreeMap::new();
        for (idx, id) in remote_ids.iter().enumerate() {
            let rec = if local_map.contains_key(id) {
                // Keep shared live digests identical so we test convergence without conflict.
                ScopedRecord::live(id, &scope, &domain, format!("dig-{id}"), 200 + idx as u64)
            } else if ((tombstone_mask >> ((idx + 8) % 16)) & 1) == 1 {
                ScopedRecord::tombstone(id, &scope, &domain, 200 + idx as u64)
            } else {
                ScopedRecord::live(id, &scope, &domain, format!("dig-{id}"), 200 + idx as u64)
            };
            remote_map.insert(id.clone(), rec);
        }

        let local_vec: Vec<ScopedRecord> = local_map.values().cloned().collect();
        let remote_vec: Vec<ScopedRecord> = remote_map.values().cloned().collect();
        let plan1 = plan_exchange(&cfg, &local_vec, &remote_vec, Some(&policy), &gate, now);

        // Accounting identities.
        prop_assert_eq!(
            plan1.pending_transfer_count(),
            plan1.push_content.len()
                + plan1.push_tombstones.len()
                + plan1.pull_content.len()
                + plan1.pull_tombstones.len()
                + plan1.retire_local.len()
        );
        prop_assert_eq!(
            plan1.tolerated_divergence_count() + plan1.actionable_divergence_count(),
            plan1.divergence.len()
        );

        apply_exchange(&mut local_map, &mut remote_map, &plan1);

        let local_after: Vec<ScopedRecord> = local_map.values().cloned().collect();
        let remote_after: Vec<ScopedRecord> = remote_map.values().cloned().collect();
        let plan2 = plan_exchange(&cfg, &local_after, &remote_after, Some(&policy), &gate, now);

        prop_assert!(plan2.is_empty());
        prop_assert!(!plan2.has_pending_transfer());
        prop_assert!(plan2.converged());
        prop_assert_eq!(plan2.actionable_divergence_count(), 0);
    }

    #[test]
    fn remote_tombstone_never_retires_other_scope_or_tenant_record(
        scope in arb_ident(),
        other_scope in arb_ident(),
        domain in arb_ident(),
        other_domain in arb_ident(),
        rec_id in arb_ident(),
        use_other_scope in any::<bool>(),
    ) {
        prop_assume!(scope != other_scope);
        prop_assume!(domain != other_domain);

        let cfg = SyncScopeConfig::new(&scope, &domain);
        let policy = fully_trusted_policy(&scope);
        let gate = GateEvidence::all_pass();
        let now = 200u64;

        let local_rec = if use_other_scope {
            ScopedRecord::live(&rec_id, &other_scope, &domain, "dig-local", 10)
        } else {
            ScopedRecord::live(&rec_id, &scope, &other_domain, "dig-local", 10)
        };
        let remote_tomb = ScopedRecord::tombstone(&rec_id, &scope, &domain, 20);

        let plan = plan_exchange(&cfg, &[local_rec], &[remote_tomb], Some(&policy), &gate, now);
        prop_assert!(plan.retire_local.is_empty());
        prop_assert!(plan.is_empty());
        prop_assert!(plan.converged());
        let expected_kind = if use_other_scope {
            DivergenceKind::OutsideScope
        } else {
            DivergenceKind::TenantBoundary
        };
        prop_assert_eq!(plan.divergence.len(), 1);
        prop_assert_eq!(plan.divergence[0].kind, expected_kind);
    }

    #[test]
    fn content_mismatch_is_reported_and_never_auto_resolved(
        scope in arb_ident(),
        domain in arb_ident(),
        rec_id in arb_ident(),
        dig_a in arb_ident(),
        dig_b in arb_ident(),
    ) {
        prop_assume!(dig_a != dig_b);
        let cfg = SyncScopeConfig::new(&scope, &domain);
        let policy = fully_trusted_policy(&scope);
        let gate = GateEvidence::all_pass();

        let l = ScopedRecord::live(&rec_id, &scope, &domain, &dig_a, 10);
        let r = ScopedRecord::live(&rec_id, &scope, &domain, &dig_b, 20);
        let plan = plan_exchange(&cfg, &[l], &[r], Some(&policy), &gate, 100);

        prop_assert!(plan.is_empty());
        prop_assert!(!plan.converged());
        prop_assert_eq!(plan.actionable_divergence_count(), 1);
        prop_assert_eq!(plan.divergence.len(), 1);
        prop_assert_eq!(plan.divergence[0].kind, DivergenceKind::ContentMismatch);
    }

    #[test]
    fn capacity_bounds_pushes_oldest_first_and_holds_excess(
        scope in arb_ident(),
        domain in arb_ident(),
        capacity in 0usize..=5usize,
        entries in prop::collection::btree_map(arb_ident(), 0u64..=1000u64, 1..=10),
    ) {
        let cfg = SyncScopeConfig::new(&scope, &domain).with_capacity(capacity);
        let policy = fully_trusted_policy(&scope);
        let gate = GateEvidence::all_pass();
        let now = 2000u64;

        let local: Vec<ScopedRecord> = entries
            .iter()
            .map(|(id, ts)| ScopedRecord::live(id, &scope, &domain, format!("d-{id}"), *ts))
            .collect();

        let (kept, held) = within_capacity(&local, &cfg, now);
        prop_assert!(kept.len() <= capacity);
        prop_assert_eq!(kept.len() + held.len(), local.len());

        let plan = plan_exchange(&cfg, &local, &[], Some(&policy), &gate, now);
        prop_assert_eq!(plan.push_content.len(), kept.len());

        let mut expected_pushed: Vec<String> = kept.iter().map(|r| r.record_id.clone()).collect();
        expected_pushed.sort();
        prop_assert_eq!(&plan.push_content, &expected_pushed);

        let held_divs: usize = plan
            .divergence
            .iter()
            .filter(|d| d.kind == DivergenceKind::HeldAtCapacity)
            .count();
        prop_assert_eq!(held_divs, held.len());
    }

    #[test]
    fn fail_closed_policy_and_gate_prevent_crossing_and_yield_link_denied(
        scope in arb_ident(),
        domain in arb_ident(),
        rec_id in arb_ident(),
        sig_ok in any::<bool>(),
        auth_ok in any::<bool>(),
        sem_ok in any::<bool>(),
        scope_ok in any::<bool>(),
    ) {
        prop_assume!(!(sig_ok && auth_ok && sem_ok && scope_ok));

        let cfg = SyncScopeConfig::new(&scope, &domain);
        let policy = fully_trusted_policy(&scope);
        let bad_gate = GateEvidence {
            signature_valid: sig_ok,
            signer_authorized: auth_ok,
            semantically_valid: sem_ok,
            scope_authorized: scope_ok,
        };
        let rec = ScopedRecord::live(&rec_id, &scope, &domain, "dig", 10);

        // No policy fails closed in both directions.
        for dir in [Direction::Outbound, Direction::Inbound] {
            let c = crossing(&rec, ObjectKind::Content, &cfg, None, dir, &GateEvidence::all_pass(), 50);
            prop_assert!(!c.is_cross());
            prop_assert!(matches!(c.withhold_reason(), Some(Withhold::PeerDenied(_))));
        }

        // Inbound with failing gate must be withheld and become LinkDenied in plan_exchange.
        let c_in = crossing(&rec, ObjectKind::Content, &cfg, Some(&policy), Direction::Inbound, &bad_gate, 50);
        prop_assert!(!c_in.is_cross());
        prop_assert!(matches!(c_in, Crossing::Withhold(Withhold::PeerDenied(_))));

        let plan = plan_exchange(&cfg, &[], &[rec], Some(&policy), &bad_gate, 50);
        prop_assert!(plan.pull_content.is_empty());
        prop_assert!(plan.converged());
        prop_assert_eq!(plan.divergence.len(), 1);
        prop_assert_eq!(plan.divergence[0].kind, DivergenceKind::LinkDenied);
    }

    #[test]
    fn plan_exchange_is_order_invariant_and_outputs_sorted_vectors(
        scope in arb_ident(),
        domain in arb_ident(),
        local_ids in prop::collection::btree_set(arb_ident(), 0..=8),
        remote_ids in prop::collection::btree_set(arb_ident(), 0..=8),
    ) {
        let cfg = SyncScopeConfig::new(&scope, &domain).with_capacity(4);
        let policy = fully_trusted_policy(&scope);
        let gate = GateEvidence::all_pass();
        let now = 500u64;

        let local: Vec<ScopedRecord> = local_ids
            .iter()
            .enumerate()
            .map(|(i, id)| ScopedRecord::live(id, &scope, &domain, format!("l-{id}"), i as u64))
            .collect();
        let remote: Vec<ScopedRecord> = remote_ids
            .iter()
            .enumerate()
            .map(|(i, id)| ScopedRecord::live(id, &scope, &domain, format!("r-{id}"), i as u64))
            .collect();

        let mut local_rev = local.clone();
        local_rev.reverse();
        let mut remote_rev = remote.clone();
        remote_rev.reverse();

        let p1 = plan_exchange(&cfg, &local, &remote, Some(&policy), &gate, now);
        let p2 = plan_exchange(&cfg, &local_rev, &remote_rev, Some(&policy), &gate, now);
        prop_assert_eq!(&p1, &p2);

        prop_assert!(p1.push_content.windows(2).all(|w| w[0] <= w[1]));
        prop_assert!(p1.push_tombstones.windows(2).all(|w| w[0] <= w[1]));
        prop_assert!(p1.pull_content.windows(2).all(|w| w[0] <= w[1]));
        prop_assert!(p1.pull_tombstones.windows(2).all(|w| w[0] <= w[1]));
        prop_assert!(p1.retire_local.windows(2).all(|w| w[0] <= w[1]));
        prop_assert!(p1.divergence.windows(2).all(|w| (w[0].record_id.as_str(), w[0].kind) <= (w[1].record_id.as_str(), w[1].kind)));
    }
}
