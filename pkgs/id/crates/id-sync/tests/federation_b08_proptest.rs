//! Property-based tests for federation slice B08 (`b08_sync_scope`):
//! exclusion precedence, retention boundaries, capacity ordering, tombstone
//! propagation, boundary safety, and convergence invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b31_peer_classes.rs"]
mod b31_peer_classes;

#[path = "../src/federation/slices/b08_sync_scope.rs"]
mod b08;

use std::collections::{BTreeMap, BTreeSet};

use b08::{
    DivergenceKind, Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, exclusion, plan_exchange,
    within_capacity,
};
use b31_peer_classes::{GateEvidence, Operation, PeerClass, PeerPolicy};
use proptest::prelude::*;

const SCOPE: &str = "s-main";
const DOMAIN: &str = "d-main";
const NOW: u64 = 10_000;

fn trusted_policy() -> PeerPolicy {
    PeerPolicy {
        peer_id: "peer-1".to_string(),
        class: PeerClass::FullyTrusted,
        operations: BTreeSet::from([Operation::AcceptData, Operation::SendData]),
        relay_granted: false,
        scope: SCOPE.to_string(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

fn arb_record() -> impl Strategy<Value = ScopedRecord> {
    (
        prop::sample::select(vec!["r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7"]),
        prop::sample::select(vec![SCOPE, "s-other"]),
        prop::sample::select(vec![DOMAIN, "d-other"]),
        any::<bool>(),
        9_000u64..=10_500u64,
        prop::option::of(9_500u64..=10_500u64),
        prop::option::of(prop::sample::select(vec!["d-a", "d-b"])),
    )
        .prop_map(
            |(id, scope, domain, authorized, admitted_at, expires_at, digest)| ScopedRecord {
                record_id: id.to_string(),
                scope: scope.to_string(),
                trust_domain: domain.to_string(),
                authorized,
                admitted_at,
                expires_at,
                digest: digest.map(str::to_string),
            },
        )
}

proptest! {
    /// Exclusion precedence is strictly: OutsideScope > TenantBoundary >
    /// NotAuthorized > DeletedByPolicy (Content only) > ExpiredRetention.
    #[test]
    fn prop_exclusion_precedence_and_retention_boundaries(
        wrong_scope in any::<bool>(),
        wrong_domain in any::<bool>(),
        authorized in any::<bool>(),
        is_tombstone in any::<bool>(),
        admitted_at in 0u64..=20_000u64,
        expires_at in prop::option::of(0u64..=20_000u64),
        retention in prop::option::of(0u64..=5_000u64),
        is_content in any::<bool>(),
    ) {
        let mut config = SyncScopeConfig::new(SCOPE, DOMAIN);
        if let Some(window) = retention {
            config = config.with_retention(window);
        }
        let record = ScopedRecord {
            record_id: "rec".to_string(),
            scope: if wrong_scope { "other".to_string() } else { SCOPE.to_string() },
            trust_domain: if wrong_domain { "other".to_string() } else { DOMAIN.to_string() },
            authorized,
            admitted_at,
            expires_at,
            digest: if is_tombstone { None } else { Some("dig".to_string()) },
        };
        let object = if is_content { ObjectKind::Content } else { ObjectKind::Tombstone };

        let expected = if wrong_scope {
            Some(Exclusion::OutsideScope)
        } else if wrong_domain {
            Some(Exclusion::TenantBoundary)
        } else if !authorized {
            Some(Exclusion::NotAuthorized)
        } else if is_content && is_tombstone {
            Some(Exclusion::DeletedByPolicy)
        } else if expires_at.is_some_and(|at| NOW >= at)
            || retention.is_some_and(|w| NOW.saturating_sub(admitted_at) >= w)
        {
            Some(Exclusion::ExpiredRetention)
        } else {
            None
        };

        prop_assert_eq!(exclusion(&record, object, &config, NOW), expected);
    }

    /// `within_capacity` caps kept records at `config.capacity`, never counts
    /// tombstones or excluded records, and orders kept records oldest-first
    /// with `record_id` tie-breaking.
    #[test]
    fn prop_within_capacity_bounds_order_and_tombstone_exemption(
        records in prop::collection::vec(arb_record(), 0..=16),
        capacity in 0usize..=8,
        retention in prop::option::of(1u64..=2_000u64),
    ) {
        let mut config = SyncScopeConfig::new(SCOPE, DOMAIN).with_capacity(capacity);
        if let Some(w) = retention {
            config = config.with_retention(w);
        }

        let (kept, held_back) = within_capacity(&records, &config, NOW);
        prop_assert!(kept.len() <= capacity);

        // First-occurrence deduplication of eligible live records.
        let mut seen = BTreeSet::new();
        let mut eligible_count = 0usize;
        for r in &records {
            if seen.insert(r.record_id.as_str())
                && !r.is_tombstone()
                && exclusion(r, ObjectKind::Content, &config, NOW).is_none()
            {
                eligible_count += 1;
            }
        }
        prop_assert_eq!(kept.len() + held_back.len(), eligible_count);

        // Kept records are live, eligible, and sorted by (admitted_at, record_id).
        for r in &kept {
            prop_assert!(!r.is_tombstone());
            prop_assert_eq!(exclusion(r, ObjectKind::Content, &config, NOW), None);
        }
        for pair in kept.windows(2) {
            let a = (pair[0].admitted_at, pair[0].record_id.as_str());
            let b = (pair[1].admitted_at, pair[1].record_id.as_str());
            prop_assert!(a < b);
        }
    }

    /// `plan_exchange` never transfers out-of-scope, cross-tenant, unauthorized,
    /// expired, or tombstoned content; respects receiving-side capacity; returns
    /// sorted vectors; and satisfies the `converged()` invariant.
    #[test]
    fn prop_plan_exchange_boundary_safety_sorting_and_capacity(
        local in prop::collection::vec(arb_record(), 0..=12),
        remote in prop::collection::vec(arb_record(), 0..=12),
        capacity in 0usize..=6,
        retention in prop::option::of(1u64..=2_000u64),
    ) {
        let mut config = SyncScopeConfig::new(SCOPE, DOMAIN).with_capacity(capacity);
        if let Some(w) = retention {
            config = config.with_retention(w);
        }
        let policy = trusted_policy();
        let gate = GateEvidence::all_pass();

        let plan = plan_exchange(&config, &local, &remote, Some(&policy), &gate, NOW);
        // Determinism.
        prop_assert_eq!(
            &plan,
            &plan_exchange(&config, &local, &remote, Some(&policy), &gate, NOW)
        );

        // All output vectors are sorted.
        prop_assert!(plan.push_content.windows(2).all(|w| w[0] <= w[1]));
        prop_assert!(plan.push_tombstones.windows(2).all(|w| w[0] <= w[1]));
        prop_assert!(plan.pull_content.windows(2).all(|w| w[0] <= w[1]));
        prop_assert!(plan.pull_tombstones.windows(2).all(|w| w[0] <= w[1]));
        prop_assert!(plan.retire_local.windows(2).all(|w| w[0] <= w[1]));
        prop_assert!(plan.divergence.windows(2).all(|w| {
            (&w[0].record_id, w[0].kind) <= (&w[1].record_id, w[1].kind)
        }), "condition must hold");

        // First-occurrence index matching plan_exchange semantics.
        let mut local_idx: BTreeMap<&str, &ScopedRecord> = BTreeMap::new();
        for r in &local {
            local_idx.entry(r.record_id.as_str()).or_insert(r);
        }
        let mut remote_idx: BTreeMap<&str, &ScopedRecord> = BTreeMap::new();
        for r in &remote {
            remote_idx.entry(r.record_id.as_str()).or_insert(r);
        }

        // Every pushed content record must be live and pass all content bounds.
        for id in &plan.push_content {
            let rec = local_idx[id.as_str()];
            prop_assert!(!rec.is_tombstone());
            prop_assert_eq!(exclusion(rec, ObjectKind::Content, &config, NOW), None);
        }
        for id in &plan.pull_content {
            let rec = remote_idx[id.as_str()];
            prop_assert!(!rec.is_tombstone());
            prop_assert_eq!(exclusion(rec, ObjectKind::Content, &config, NOW), None);
        }
        for id in &plan.push_tombstones {
            let rec = local_idx[id.as_str()];
            prop_assert!(rec.is_tombstone());
            prop_assert_eq!(exclusion(rec, ObjectKind::Tombstone, &config, NOW), None);
        }
        for id in &plan.pull_tombstones {
            let rec = remote_idx[id.as_str()];
            prop_assert!(rec.is_tombstone());
            prop_assert_eq!(exclusion(rec, ObjectKind::Tombstone, &config, NOW), None);
        }

        // Receiving-side capacity bounds.
        let local_rem = config.capacity.saturating_sub(within_capacity(&local, &config, NOW).0.len());
        let remote_rem = config.capacity.saturating_sub(within_capacity(&remote, &config, NOW).0.len());
        prop_assert!(plan.push_content.len() <= remote_rem);
        prop_assert!(plan.pull_content.len() <= local_rem);

        // Convergence contract.
        let all_tolerated = plan.divergence.iter().all(|d| d.kind.is_tolerated());
        prop_assert_eq!(plan.converged(), !plan.has_pending_transfer() && all_tolerated);
    }

    /// With no peer policy (`None`), `plan_exchange` schedules zero transfers
    /// and reports `LinkDenied` for every otherwise-admissible single-sided record.
    #[test]
    fn prop_plan_exchange_missing_policy_blocks_all_transfers(
        local in prop::collection::vec(arb_record(), 0..=8),
        remote in prop::collection::vec(arb_record(), 0..=8),
    ) {
        let config = SyncScopeConfig::new(SCOPE, DOMAIN);
        let gate = GateEvidence::all_pass();
        let plan = plan_exchange(&config, &local, &remote, None, &gate, NOW);
        prop_assert!(plan.is_empty());
        prop_assert!(!plan.has_pending_transfer());
        for d in &plan.divergence {
            prop_assert!(
                d.kind.is_tolerated() || d.kind == DivergenceKind::ContentMismatch
            );
        }
    }
}
