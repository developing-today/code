//! Cross-module property-based tests for `b08_sync_scope` and `b21_result_dedup`
//! (Run 42, `20261224-002957`, Refs #4406).
//!
//! Covers:
//! - `b08_sync_scope::{exclusion, crossing, within_capacity, plan_exchange}` precedence
//!   ordering, retention boundary semantics, capacity determinism, and convergence.
//! - `b21_result_dedup::{ResultSet, RequestCoordinator, reauthorize}` order-independent
//!   deduplication & digest stability, conflicting-body rejection, in-flight attachment,
//!   cache eviction without rerun, and reauthorization denial.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::federation::slices::b08_sync_scope::{
    Crossing, Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, Withhold, crossing, exclusion,
    plan_exchange, within_capacity,
};
use id_sync::federation::slices::b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit, reauthorize,
};
use id_sync::federation::slices::b31_peer_classes::{
    Direction, GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn full_policy() -> PeerPolicy {
    let mut operations = BTreeSet::new();
    operations.insert(Operation::AcceptData);
    operations.insert(Operation::SendData);
    PeerPolicy {
        peer_id: "peer-sync".to_owned(),
        class: PeerClass::FullyTrusted,
        operations,
        relay_granted: false,
        scope: "scope-a".to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn b08_exclusion_precedence_and_retention_boundaries(
        same_scope in any::<bool>(),
        same_domain in any::<bool>(),
        authorized in any::<bool>(),
        is_tombstone in any::<bool>(),
        is_content_obj in any::<bool>(),
        admitted_at in 0_u64..1_000_u64,
        retention in 1_u64..500_u64,
        now in 0_u64..2_000_u64,
    ) {
        let config = SyncScopeConfig::new("scope-a", "tenant-1").with_retention(retention);
        let mut record = if is_tombstone {
            ScopedRecord::tombstone(
                "rec-1",
                if same_scope { "scope-a" } else { "scope-b" },
                if same_domain { "tenant-1" } else { "tenant-2" },
                admitted_at,
            )
        } else {
            ScopedRecord::live(
                "rec-1",
                if same_scope { "scope-a" } else { "scope-b" },
                if same_domain { "tenant-1" } else { "tenant-2" },
                "digest-1",
                admitted_at,
            )
        };
        record.authorized = authorized;

        let obj = if is_content_obj {
            ObjectKind::Content
        } else {
            ObjectKind::Tombstone
        };
        let got = exclusion(&record, obj, &config, now);

        let expected = if !same_scope {
            Some(Exclusion::OutsideScope)
        } else if !same_domain {
            Some(Exclusion::TenantBoundary)
        } else if !authorized {
            Some(Exclusion::NotAuthorized)
        } else if is_content_obj && is_tombstone {
            Some(Exclusion::DeletedByPolicy)
        } else if now.saturating_sub(admitted_at) >= retention {
            Some(Exclusion::ExpiredRetention)
        } else {
            None
        };
        prop_assert_eq!(got, expected);

        let policy = full_policy();
        let cross_res = crossing(
            &record,
            obj,
            &config,
            Some(&policy),
            Direction::Inbound,
            &GateEvidence::all_pass(),
            now,
        );
        match expected {
            Some(ex) => prop_assert_eq!(cross_res, Crossing::Withhold(Withhold::Excluded(ex))),
            None => prop_assert_eq!(cross_res, Crossing::Cross),
        }
    }

    #[test]
    fn b08_within_capacity_and_plan_exchange_convergence(
        cap in 0_usize..=6_usize,
        admitted_times in prop::collection::vec(0_u64..500_u64, 0..=10),
    ) {
        let config = SyncScopeConfig::new("scope-a", "tenant-1").with_capacity(cap);
        let records: Vec<ScopedRecord> = admitted_times
            .iter()
            .enumerate()
            .map(|(i, &ts)| {
                ScopedRecord::live(format!("rec-{i:02}"), "scope-a", "tenant-1", format!("dig-{i}"), ts)
            })
            .collect();

        let (kept, held_back) = within_capacity(&records, &config, 600);
        prop_assert!(kept.len() <= cap);
        prop_assert_eq!(kept.len() + held_back.len(), records.len());

        // Kept records are sorted by (admitted_at, record_id).
        for pair in kept.windows(2) {
            prop_assert!(
                (pair[0].admitted_at, &pair[0].record_id)
                    <= (pair[1].admitted_at, &pair[1].record_id)
            );
        }

        // Identical local and remote snapshots converge immediately with zero pending transfers.
        let policy = full_policy();
        let plan = plan_exchange(
            &config,
            &records,
            &records,
            Some(&policy),
            &GateEvidence::all_pass(),
            600,
        );
        prop_assert!(plan.is_empty());
        prop_assert!(!plan.has_pending_transfer());
        prop_assert!(plan.converged());
    }

    #[test]
    fn b21_result_set_dedup_order_independence_and_conflict_rejection(
        id1 in any::<[u8; 32]>(),
        id2 in any::<[u8; 32]>(),
        body1 in any::<[u8; 32]>(),
        body2 in any::<[u8; 32]>(),
        peer_a in any::<[u8; 32]>(),
        peer_b in any::<[u8; 32]>(),
        proof_a in prop::collection::vec(any::<u8>(), 1..=24),
        proof_b in prop::collection::vec(any::<u8>(), 1..=24),
    ) {
        prop_assume!(id1 != id2);
        prop_assume!(peer_a != peer_b);

        let mut set_ab = ResultSet::new();
        prop_assert_eq!(set_ab.register(id1, body1, peer_a, proof_a.clone()), Registration::New);
        prop_assert_eq!(set_ab.register(id1, body1, peer_b, proof_b.clone()), Registration::Merged);
        prop_assert_eq!(set_ab.register(id2, body2, peer_a, proof_a.clone()), Registration::New);

        // Opposite insertion order yields identical canonical digest.
        let mut set_ba = ResultSet::new();
        prop_assert_eq!(set_ba.register(id2, body2, peer_a, proof_a.clone()), Registration::New);
        // First sighting of id1 in set_ba is New, not Merged.
        prop_assert_eq!(set_ba.register(id1, body1, peer_b, proof_b), Registration::New);
        prop_assert_eq!(set_ba.register(id1, body1, peer_a, proof_a), Registration::Merged);

        prop_assert_eq!(set_ab.len(), 2);
        prop_assert_eq!(set_ab.digest(), set_ba.digest());
        prop_assert_eq!(set_ab.get(&id1).unwrap().provenance.len(), 2);

        // Offering a conflicting body digest for id1 is refused without mutating body_digest.
        let mut bad_body = body1;
        bad_body[0] ^= 0xFF;
        prop_assert_eq!(
            set_ab.register(id1, bad_body, peer_b, vec![9u8]),
            Registration::ConflictingBody
        );
        prop_assert_eq!(set_ab.get(&id1).unwrap().body_digest, body1);

        // Reauthorization denies if peer_b is no longer authorized.
        prop_assert!(reauthorize(&set_ab, |p| *p == peer_a || *p == peer_b));
        prop_assert!(!reauthorize(&set_ab, |p| *p == peer_a));
    }

    #[test]
    fn b21_request_coordinator_lifecycle_eviction_and_expiry(
        req in any::<[u8; 32]>(),
        res1 in any::<[u8; 32]>(),
        res2 in any::<[u8; 32]>(),
        result_id in any::<[u8; 32]>(),
        body in any::<[u8; 32]>(),
        peer in any::<[u8; 32]>(),
        now in 10_u64..1_000_u64,
        ttl in 5_u64..500_u64,
    ) {
        prop_assume!(res1 != res2);
        let expires_at = now + ttl;
        let mut coord = RequestCoordinator::new(2);

        prop_assert_eq!(
            coord.observe(req, res1, expires_at, now),
            ShortCircuit::NewWork { reservation: res1 }
        );
        // Duplicate while in-flight attaches to original reservation, never res2.
        prop_assert_eq!(
            coord.observe(req, res2, expires_at, now),
            // Production counts additional attachments: the first
            // duplicate attach reports attachments: 1.
            ShortCircuit::Attached {
                reservation: res1,
                attachments: 1,
            }
        );

        let mut rs = ResultSet::new();
        rs.register(result_id, body, peer, vec![1, 2, 3]);

        // Completing with wrong reservation fails with ReservationMismatch.
        prop_assert_eq!(
            coord.complete(req, res2, rs.clone()),
            Err(DedupError::ReservationMismatch)
        );
        prop_assert!(coord.complete(req, res1, rs.clone()).is_ok());

        // Subsequent observation returns Cached results and respects reauthorization.
        let cached = coord.observe(req, res2, expires_at, now);
        prop_assert_eq!(cached.clone(), ShortCircuit::Cached { results: rs });
        prop_assert_eq!(
            cached.reauthorized(|p| *p != peer),
            ShortCircuit::ReauthorizationDenied
        );

        // Evicting results before expiry reports ResultEvicted, never rerunning work.
        prop_assert!(coord.evict_results(&req, now));
        prop_assert_eq!(
            coord.observe(req, res2, expires_at, now),
            ShortCircuit::ResultEvicted { reservation: res1 }
        );

        // At/after expiry, observe reports Expired and prune removes the entry.
        prop_assert_eq!(coord.observe(req, res2, expires_at, expires_at), ShortCircuit::Expired);
        prop_assert_eq!(coord.prune(expires_at), 1);
        prop_assert!(coord.is_empty());
    }
}
