//! Cross-module property-based tests for B16 fan-out budgets, B20 request
//! identity/dedup, and B22 duplicate/loop notices (#10263, #10160, #10184, #10230).
//!
//! Producer batch `20261222-170748` (seed `5432332a3f34985461d190e2aa1383066d44164cc2f682a61201f6ed3d3171d0`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b20_request_identity.rs"]
#[allow(dead_code)]
mod b20_request_identity;

#[path = "../src/federation/slices/b16_fanout_budget.rs"]
#[allow(dead_code)]
mod b16_fanout_budget;

#[path = "../src/federation/slices/b17_query_grants.rs"]
#[allow(dead_code)]
mod b17_query_grants;

#[path = "../src/federation/slices/b22_loop_inform.rs"]
#[allow(dead_code)]
mod b22_loop_inform;

use std::collections::BTreeMap;

use b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use b17_query_grants::{OriginQuery, RelayGrant};
use b20_request_identity::{
    OriginKey, OriginNonce, OutcomeId, QueryBinding, RequestId, RequestIdentity,
};
use b22_loop_inform::{Arrival, LoopInformer, NoticeKind, verify_notice};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

fn make_vector(hops: u64, peers: u64, work: u64, bytes: u64) -> Vector {
    let mut vec = BTreeMap::new();
    vec.insert(Dimension::Hops, hops);
    vec.insert(Dimension::PeerSlots, peers);
    vec.insert(Dimension::Work, work);
    vec.insert(Dimension::Bytes, bytes);
    vec
}

fn make_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn b20_identity_binding_and_b16_ledger_conservation(
        origin_byte in any::<u8>(),
        nonce_byte in any::<u8>(),
        digest_byte in any::<u8>(),
        scope_bytes in prop::collection::vec(any::<u8>(), 1..32),
        issued_at in 100_u64..10_000_u64,
        ttl in 10_u64..5_000_u64,
        hops in 1_u32..8_u32,
        cap_peers in 2_u64..64_u64,
        req_peers in 1_u64..64_u64,
        use_peers in 0_u64..64_u64,
    ) {
        let origin: OriginKey = [origin_byte; 32];
        let nonce: OriginNonce = [nonce_byte; 32];
        let expires_at = issued_at.saturating_add(ttl);
        let binding = QueryBinding {
            query_digest: [digest_byte; 32],
            scope: scope_bytes,
            issued_at,
            expires_at,
            initial_max_hops: hops,
        };
        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert!(identity.binding_is_valid());
        prop_assert_eq!(identity.id, RequestId::derive(&origin, &nonce, &binding));

        // Tampering any binding field invalidates stateless binding check.
        let mut tampered = identity.clone();
        tampered.binding.initial_max_hops = tampered.binding.initial_max_hops.wrapping_add(1);
        prop_assert!(!tampered.binding_is_valid());

        // ScopedLedger conservation for Query(id) + Node scopes.
        let qscope = Scope::Query(identity.id);
        let mut limits = BTreeMap::new();
        for sc in [&qscope, &Scope::Node] {
            limits.insert((sc.clone(), Dimension::Hops), u64::from(hops));
            limits.insert((sc.clone(), Dimension::PeerSlots), cap_peers);
            limits.insert((sc.clone(), Dimension::Work), 1_000);
            limits.insert((sc.clone(), Dimension::Bytes), 65_536);
        }
        let mut ledger = ScopedLedger::new(limits, 60);
        let res_id = identity.id.0;
        let vec = make_vector(u64::from(hops), req_peers, 100, 1_024);
        let scopes = vec![qscope.clone(), Scope::Node];

        let res = ledger.reserve(res_id, vec.clone(), scopes.clone(), expires_at, issued_at);
        if req_peers > cap_peers {
            prop_assert_eq!(res, Err(BudgetError::OverCap(qscope.clone(), Dimension::PeerSlots)));
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);
            prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::PeerSlots), 0);
        } else {
            prop_assert_eq!(res, Ok(vec.clone()));
            // Idempotent retry under identical binding never double-counts.
            prop_assert_eq!(
                ledger.reserve(res_id, vec.clone(), scopes.clone(), expires_at, issued_at),
                Ok(vec)
            );
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), req_peers);

            // Altered binding under same reservation id is rejected.
            let alt_vec = make_vector(u64::from(hops), req_peers.saturating_add(1), 100, 1_024);
            prop_assert_eq!(
                ledger.reserve(res_id, alt_vec, scopes, expires_at, issued_at),
                Err(BudgetError::BindingConflict)
            );

            // Record use and verify held + spent <= cap, then close refunds only unused hold.
            let mut delta = BTreeMap::new();
            delta.insert(Dimension::PeerSlots, use_peers);
            let use_res = ledger.record_use(&res_id, &delta, issued_at);
            if use_peers > req_peers {
                prop_assert_eq!(use_res, Err(BudgetError::OverReservation(Dimension::PeerSlots)));
                prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::PeerSlots), 0);
            } else {
                prop_assert_eq!(use_res, Ok(()));
                prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::PeerSlots), use_peers);
                prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), req_peers - use_peers);
                let refunded = ledger.close(&res_id).expect("open reservation closes");
                prop_assert_eq!(refunded.get(&Dimension::PeerSlots).copied().unwrap_or(0), req_peers - use_peers);
                prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);
                prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::PeerSlots), use_peers);
            }
        }
    }

    #[test]
    fn b16_child_allocator_hops_and_additive_bounds(
        hops in 0_u64..6_u64,
        peers in 1_u64..32_u64,
        child_peers in 0_u64..40_u64,
        child_hops in 0_u64..6_u64,
    ) {
        let grant = Grant {
            request_id: RequestId([7; 32]),
            vector: make_vector(hops, peers, 500, 4_096),
            deadline: 1_000,
        };
        let mut alloc = ChildAllocator::new(grant);
        let child_vec = make_vector(child_hops, child_peers, 100, 512);
        let res = alloc.allocate("peer-a", child_vec, 500);

        if hops == 0 {
            prop_assert_eq!(res, Err(AllocError::NoHopsLeft));
            prop_assert!(alloc.children().is_empty());
        } else if child_hops >= hops {
            prop_assert_eq!(res, Err(AllocError::TooDeep));
            prop_assert!(alloc.children().is_empty());
        // The forward itself costs 1 PeerSlot (b16 committed()), so
        // child_peers == peers already exhausts the grant.
        } else if child_peers >= peers {
            prop_assert_eq!(res, Err(AllocError::Exhausted(Dimension::PeerSlots)));
            prop_assert!(alloc.children().is_empty());
        } else {
            let child_grant = res.expect("valid child allocation");
            prop_assert_eq!(child_grant.deadline, 1_000);
            prop_assert_eq!(child_grant.vector.get(&Dimension::Hops).copied(), Some(child_hops));
            let rem = alloc.remaining();
            prop_assert_eq!(rem.get(&Dimension::PeerSlots).copied().unwrap_or(0), peers - child_peers - 1);
        }
    }

    #[test]
    fn b22_loop_and_duplicate_notice_invariants(
        origin_seed in 1_u8..20_u8,
        relay_a_seed in 21_u8..40_u8,
        relay_b_seed in 41_u8..60_u8,
        nonce_byte in any::<u8>(),
        outcome_byte in any::<u8>(),
        inform_dups in any::<bool>(),
    ) {
        let origin_key = make_key(origin_seed);
        let relay_a_key = make_key(relay_a_seed);
        let relay_b_key = make_key(relay_b_seed);

        let now = 500_u64;
        let binding = QueryBinding {
            query_digest: [0xAB; 32],
            scope: b"world/demo".to_vec(),
            issued_at: 400,
            expires_at: 900,
            initial_max_hops: 4,
        };
        let query = OriginQuery::sign(&origin_key, [nonce_byte; 32], binding);

        let mut informer_a = LoopInformer::new(relay_a_key.clone(), 16, 60);
        informer_a.set_inform_duplicates(inform_dups);

        // First direct arrival runs.
        prop_assert_eq!(informer_a.arrive(&query, &[], true, now), Arrival::Run);

        // Second direct arrival is DuplicateInFlight; notice emitted iff inform_dups is true.
        match informer_a.arrive(&query, &[], true, now) {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(completed, None);
                if inform_dups {
                    let n = notice.expect("notice expected when inform_duplicates is true");
                    prop_assert_eq!(n.kind, NoticeKind::DuplicateInFlight);
                    prop_assert!(verify_notice(&query, &n).is_ok());
                    prop_assert_eq!(n.recipients(), vec![query.origin]);
                } else {
                    prop_assert!(notice.is_none());
                }
            }
            other => prop_assert!(false, "expected Duplicate, got {other:?}"),
        }

        // Completing the request caches the deterministic outcome.
        let outcome: OutcomeId = [outcome_byte; 32];
        prop_assert!(informer_a.complete(&query, outcome).is_ok());
        match informer_a.arrive(&query, &[], true, now) {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(completed, Some(outcome));
                if inform_dups {
                    let n = notice.expect("completed duplicate notice expected");
                    prop_assert_eq!(n.kind, NoticeKind::DuplicateCompleted { outcome });
                    prop_assert!(verify_notice(&query, &n).is_ok());
                } else {
                    prop_assert!(notice.is_none());
                }
            }
            other => prop_assert!(false, "expected DuplicateCompleted, got {other:?}"),
        }

        // A relay cycle A -> B -> A always emits a verifiable Loop notice addressed to origin and B.
        let peer_a = relay_a_key.verifying_key().to_bytes();
        let peer_b = relay_b_key.verifying_key().to_bytes();
        let grant_ab = RelayGrant::issue(&relay_a_key, &query, None, peer_b, 850);
        let grant_ba = RelayGrant::issue(&relay_b_key, &query, Some(&grant_ab), peer_a, 800);
        match informer_a.arrive(&query, &[grant_ab, grant_ba], false, now) {
            Arrival::Loop { notice } => {
                prop_assert_eq!(notice.kind, NoticeKind::Loop);
                prop_assert!(verify_notice(&query, &notice).is_ok());
                let recips = notice.recipients();
                prop_assert!(recips.contains(&query.origin));
                prop_assert!(recips.contains(&peer_b));
            }
            other => prop_assert!(false, "expected Loop, got {other:?}"),
        }
    }
}
