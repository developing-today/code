//! Property-based audit suite for `id-sync` slice B08 (`b08_sync_scope`).
//!
//! Covers implicit-trust sync scope boundaries, retention expiry saturation,
//! exclusion precedence, capacity partitioning, and exchange-plan symmetry
//! and isolation (Refs #10209).

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../src/federation/slices/b31_peer_classes.rs"]
mod b31_peer_classes;

#[path = "../src/federation/slices/b08_sync_scope.rs"]
mod b08;

use std::collections::BTreeSet;

use b08::{
    Crossing, DivergenceKind, Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, Withhold,
    crossing, exclusion, plan_exchange, within_capacity,
};
use b31_peer_classes::{Direction, GateEvidence, Operation, PeerClass, PeerPolicy};
use proptest::prelude::*;

const SCOPE: &str = "scope-main";
const DOMAIN: &str = "domain-main";

fn both_ops_policy() -> PeerPolicy {
    PeerPolicy {
        peer_id: "peer-audit".to_string(),
        class: PeerClass::FullyTrusted,
        operations: BTreeSet::from([Operation::AcceptData, Operation::SendData]),
        relay_granted: false,
        scope: SCOPE.to_string(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

fn arb_record(idx: usize) -> impl Strategy<Value = ScopedRecord> {
    (
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        0_u64..10_000,
        prop::option::of(0_u64..10_000),
        0_u8..4,
    )
        .prop_map(
            move |(
                in_scope,
                in_domain,
                authorized,
                is_tomb,
                admitted_at,
                expires_at,
                digest_id,
            )| {
                let scope = if in_scope { SCOPE } else { "scope-other" };
                let domain = if in_domain { DOMAIN } else { "domain-other" };
                let id = format!("rec-{idx:02}");
                let mut rec = if is_tomb {
                    ScopedRecord::tombstone(id, scope, domain, admitted_at)
                } else {
                    ScopedRecord::live(id, scope, domain, format!("dig-{digest_id}"), admitted_at)
                };
                rec.authorized = authorized;
                rec.expires_at = expires_at;
                rec
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn retention_boundary_saturates_without_overflow(
        admitted_at in prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()],
        now in prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()],
        window in prop::option::of(prop_oneof![Just(0_u64), Just(1_u64), Just(u64::MAX), any::<u64>()]),
        expires_at in prop::option::of(prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()]),
    ) {
        let mut cfg = SyncScopeConfig::new(SCOPE, DOMAIN);
        if let Some(w) = window {
            cfg = cfg.with_retention(w);
        }
        let mut rec = ScopedRecord::live("r1", SCOPE, DOMAIN, "d1", admitted_at);
        rec.expires_at = expires_at;

        let expected = expires_at.is_some_and(|at| now >= at)
            || window.is_some_and(|w| now.saturating_sub(admitted_at) >= w);
        prop_assert_eq!(cfg.expired(&rec, now), expected);
    }

    #[test]
    fn exclusion_precedence_and_crossing_consistency(
        in_scope in any::<bool>(),
        in_domain in any::<bool>(),
        authorized in any::<bool>(),
        is_tomb in any::<bool>(),
        request_tomb in any::<bool>(),
        admitted_at in 0_u64..5_000,
        now in 0_u64..5_000,
        retention in prop::option::of(0_u64..2_000),
        has_policy in any::<bool>(),
    ) {
        let mut cfg = SyncScopeConfig::new(SCOPE, DOMAIN);
        if let Some(r) = retention {
            cfg = cfg.with_retention(r);
        }
        let scope = if in_scope { SCOPE } else { "other-scope" };
        let domain = if in_domain { DOMAIN } else { "other-domain" };
        let mut rec = if is_tomb {
            ScopedRecord::tombstone("r1", scope, domain, admitted_at)
        } else {
            ScopedRecord::live("r1", scope, domain, "d1", admitted_at)
        };
        rec.authorized = authorized;

        let kind = if request_tomb {
            ObjectKind::Tombstone
        } else {
            ObjectKind::Content
        };
        let exc = exclusion(&rec, kind, &cfg, now);

        let expected = if !in_scope {
            Some(Exclusion::OutsideScope)
        } else if !in_domain {
            Some(Exclusion::TenantBoundary)
        } else if !authorized {
            Some(Exclusion::NotAuthorized)
        } else if is_tomb && matches!(kind, ObjectKind::Content) {
            Some(Exclusion::DeletedByPolicy)
        } else if cfg.expired(&rec, now) {
            Some(Exclusion::ExpiredRetention)
        } else {
            None
        };
        prop_assert_eq!(exc, expected);

        if let Some(reason) = exc {
            prop_assert!(!reason.as_str().is_empty());
            prop_assert!(!reason.to_string().is_empty());
            let dk = reason.divergence_kind();
            prop_assert!(!dk.as_str().is_empty());
            prop_assert!(!dk.to_string().is_empty());
        }

        let policy = has_policy.then(both_ops_policy);
        let gate = GateEvidence::all_pass();
        let res = crossing(&rec, kind, &cfg, policy.as_ref(), Direction::Outbound, &gate, now);
        match (exc, has_policy) {
            (Some(reason), _) => {
                prop_assert!(!res.is_cross());
                prop_assert_eq!(res.withhold_reason(), Some(Withhold::Excluded(reason)));
            }
            (None, false) => {
                prop_assert!(!res.is_cross());
                prop_assert!(matches!(res, Crossing::Withhold(Withhold::PeerDenied(_))));
            }
            (None, true) => {
                prop_assert!(res.is_cross());
                prop_assert_eq!(res.withhold_reason(), None);
            }
        }
    }

    #[test]
    fn within_capacity_enforces_bound_and_oldest_first_partition(
        capacity in 0_usize..10,
        now in 0_u64..10_000,
        retention in prop::option::of(1_u64..5_000),
        records in (0_usize..8).prop_flat_map(|n| {
            let strats: Vec<_> = (0..n).map(arb_record).collect();
            strats
        }),
    ) {
        let mut cfg = SyncScopeConfig::new(SCOPE, DOMAIN).with_capacity(capacity);
        if let Some(r) = retention {
            cfg = cfg.with_retention(r);
        }

        let (kept, held) = within_capacity(&records, &cfg, now);
        prop_assert!(kept.len() <= capacity);

        let kept_ids: BTreeSet<&str> = kept.iter().map(|r| r.record_id.as_str()).collect();
        let held_ids: BTreeSet<&str> = held.iter().map(String::as_str).collect();
        prop_assert!(kept_ids.is_disjoint(&held_ids));

        for pair in kept.windows(2) {
            let a = pair[0];
            let b = pair[1];
            prop_assert!((a.admitted_at, a.record_id.as_str()) <= (b.admitted_at, b.record_id.as_str()));
        }

        for r in &kept {
            prop_assert!(!r.is_tombstone());
            prop_assert_eq!(r.scope.as_str(), SCOPE);
            prop_assert_eq!(r.trust_domain.as_str(), DOMAIN);
            prop_assert!(r.authorized);
            prop_assert!(!cfg.expired(r, now));
        }
    }

    #[test]
    fn plan_exchange_identical_sets_converge_and_counts_match(
        capacity in 1_usize..12,
        now in 0_u64..10_000,
        records in (0_usize..8).prop_flat_map(|n| {
            let strats: Vec<_> = (0..n).map(arb_record).collect();
            strats
        }),
    ) {
        let cfg = SyncScopeConfig::new(SCOPE, DOMAIN).with_capacity(capacity);
        let policy = both_ops_policy();
        let gate = GateEvidence::all_pass();

        let plan = plan_exchange(&cfg, &records, &records, Some(&policy), &gate, now);
        prop_assert!(plan.push_content.is_empty());
        prop_assert!(plan.pull_content.is_empty());
        prop_assert!(plan.push_tombstones.is_empty());
        prop_assert!(plan.pull_tombstones.is_empty());
        prop_assert!(plan.retire_local.is_empty());
        prop_assert_eq!(plan.pending_transfer_count(), 0);
        prop_assert!(!plan.has_pending_transfer());
        prop_assert!(plan.converged());

        let tol = plan.divergence.iter().filter(|d| d.kind.is_tolerated()).count();
        let act = plan.divergence.iter().filter(|d| !d.kind.is_tolerated()).count();
        prop_assert_eq!(plan.tolerated_divergence_count(), tol);
        prop_assert_eq!(plan.actionable_divergence_count(), act);
        prop_assert_eq!(act, 0);
    }

    #[test]
    fn plan_exchange_symmetry_and_boundary_isolation(
        capacity in 1_usize..12,
        now in 0_u64..10_000,
        local in (0_usize..6).prop_flat_map(|n| {
            let strats: Vec<_> = (0..n).map(arb_record).collect();
            strats
        }),
        remote in (0_usize..6).prop_flat_map(|n| {
            let strats: Vec<_> = (0..n).map(arb_record).collect();
            strats
        }),
    ) {
        let cfg = SyncScopeConfig::new(SCOPE, DOMAIN).with_capacity(capacity);
        let policy = both_ops_policy();
        let gate = GateEvidence::all_pass();

        let fwd = plan_exchange(&cfg, &local, &remote, Some(&policy), &gate, now);
        let rev = plan_exchange(&cfg, &remote, &local, Some(&policy), &gate, now);

        prop_assert_eq!(&fwd.push_content, &rev.pull_content);
        prop_assert_eq!(&fwd.pull_content, &rev.push_content);

        // Tombstone symmetry has one deliberate production exception:
        // when one side holds a tombstone and the other side holds
        // *content* for the same id that is itself excluded, the
        // tombstone-holding side still plans to push its tombstone,
        // but the reversed plan refuses to retire the excluded local
        // content under a remote tombstone (production guard in
        // `plan_exchange`: "a scoped remote tombstone can never retire
        // another tenant's or another scope's record that shares a
        // record id"). Exclude those guarded ids from the tombstone
        // symmetry comparison and assert the guard itself below.
        let mut guarded: BTreeSet<&str> = BTreeSet::new();
        for l in &local {
            if l.is_tombstone() {
                if let Some(r) = remote.iter().find(|r| r.record_id == l.record_id) {
                    if !r.is_tombstone()
                        && exclusion(r, ObjectKind::Content, &cfg, now).is_some()
                    {
                        guarded.insert(l.record_id.as_str());
                    }
                }
            }
        }
        for r in &remote {
            if r.is_tombstone() {
                if let Some(l) = local.iter().find(|l| l.record_id == r.record_id) {
                    if !l.is_tombstone()
                        && exclusion(l, ObjectKind::Content, &cfg, now).is_some()
                    {
                        guarded.insert(r.record_id.as_str());
                    }
                }
            }
        }
        let unguarded = |v: &Vec<String>| -> Vec<String> {
            v.iter()
                .filter(|id| !guarded.contains(id.as_str()))
                .cloned()
                .collect()
        };
        // The reversed counterpart of a pushed tombstone is a pulled
        // tombstone when the other side holds nothing for the id, and
        // a local retirement (`retire_local`) when the other side
        // still holds content for it: compare against the union.
        let unguarded_union = |a: &Vec<String>, b: &Vec<String>| -> Vec<String> {
            a.iter()
                .chain(b.iter())
                .filter(|id| !guarded.contains(id.as_str()))
                .cloned()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect()
        };
        prop_assert_eq!(
            unguarded(&fwd.push_tombstones),
            unguarded_union(&rev.pull_tombstones, &rev.retire_local)
        );
        prop_assert_eq!(
            unguarded_union(&fwd.pull_tombstones, &fwd.retire_local),
            unguarded(&rev.push_tombstones)
        );
        // The guard: excluded local content is never retired under a
        // remote tombstone, in either direction.
        for id in &guarded {
            prop_assert!(!fwd.retire_local.contains(&id.to_string()));
            prop_assert!(!rev.retire_local.contains(&id.to_string()));
        }

        let expected_pending = fwd.push_content.len()
            + fwd.push_tombstones.len()
            + fwd.pull_content.len()
            + fwd.pull_tombstones.len()
            + fwd.retire_local.len();
        prop_assert_eq!(fwd.pending_transfer_count(), expected_pending);

        // Excluded records must never cross in either direction.
        for rec in &local {
            if exclusion(rec, ObjectKind::Content, &cfg, now).is_some() {
                prop_assert!(!fwd.push_content.contains(&rec.record_id));
            }
            if exclusion(rec, ObjectKind::Tombstone, &cfg, now).is_some() {
                prop_assert!(!fwd.push_tombstones.contains(&rec.record_id));
            }
        }
        for rec in &remote {
            if exclusion(rec, ObjectKind::Content, &cfg, now).is_some() {
                prop_assert!(!fwd.pull_content.contains(&rec.record_id));
            }
            if exclusion(rec, ObjectKind::Tombstone, &cfg, now).is_some() {
                prop_assert!(!fwd.pull_tombstones.contains(&rec.record_id));
            }
        }

        // Verify DivergenceKind::is_tolerated matches expected partition.
        for d in &fwd.divergence {
            let expected_tol = matches!(
                d.kind,
                DivergenceKind::OutsideScope
                    | DivergenceKind::TenantBoundary
                    | DivergenceKind::NotAuthorized
                    | DivergenceKind::ExpiredRetention
                    | DivergenceKind::HeldAtCapacity
                    | DivergenceKind::LinkDenied
            );
            prop_assert_eq!(d.kind.is_tolerated(), expected_tol);
        }
    }
}
