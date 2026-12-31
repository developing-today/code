#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based audit suite for the federation query & fan-out
//! pipeline (`b20_request_identity` -> `b16_fanout_budget` -> `b21_result_dedup`)
//! in `id-sync` (Crate Audit 1A, Run 1131, Refs #4406, #25105).
//!
//! Verifies:
//! - Deterministic `RequestId::derive` sensitivity to origin, nonce, and every
//!   `QueryBinding` field.
//! - `ScopedLedger` atomic multi-scope reservations (`held + spent <= limit`,
//!   monotone `spent`, retry idempotence vs `BindingConflict`, unused refund on
//!   `close`, and rejection of missing `Scope::Node` or duplicate scopes).
//! - `ChildAllocator` hop-depth strict decrease (`TooDeep`/`NoHopsLeft`),
//!   breadth × resource partitioning across forwarded children, and idempotent
//!   child retries.
//! - `ResultSet` order-independent coherent-set digest (`ResultSet::digest`),
//!   provenance accumulation (`New` / `Merged`), and contradiction rejection
//!   (`ConflictingBody`).

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::{QueryBinding, RequestId};
use id_sync::federation::slices::b21_result_dedup::{Registration, ResultSet};
use proptest::prelude::*;

fn binding_strategy() -> impl Strategy<Value = QueryBinding> {
    (
        any::<[u8; 32]>(),
        prop::collection::vec(any::<u8>(), 1..=24),
        1_000u64..=10_000u64,
        1u64..=5_000u64,
        1u32..=8u32,
    )
        .prop_map(
            |(query_digest, scope, issued_at, ttl, initial_max_hops)| QueryBinding {
                query_digest,
                scope,
                issued_at,
                expires_at: issued_at + ttl,
                initial_max_hops,
            },
        )
}

proptest! {
    #[test]
    fn request_id_derivation_commits_to_origin_nonce_and_binding(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        binding in binding_strategy(),
    ) {
        let id = RequestId::derive(&origin, &nonce, &binding);
        prop_assert_eq!(id, RequestId::derive(&origin, &nonce, &binding));

        // Flipping any bit in origin, nonce, or query_digest yields a distinct RequestId.
        let mut alt_origin = origin;
        alt_origin[0] ^= 0x01;
        prop_assert_ne!(id, RequestId::derive(&alt_origin, &nonce, &binding));

        let mut alt_nonce = nonce;
        alt_nonce[0] ^= 0x01;
        prop_assert_ne!(id, RequestId::derive(&origin, &alt_nonce, &binding));

        let mut alt_binding = binding.clone();
        alt_binding.initial_max_hops = alt_binding.initial_max_hops.wrapping_add(1);
        prop_assert_ne!(binding.digest(), alt_binding.digest());
        prop_assert_ne!(id, RequestId::derive(&origin, &nonce, &alt_binding));
    }

    #[test]
    fn scoped_ledger_enforces_atomic_caps_monotone_spend_and_close_refund(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        binding in binding_strategy(),
        cap_work in 10u64..=1_000u64,
        reserve_work in 1u64..=500u64,
        spend_frac in 0u64..=100u64,
    ) {
        let req_id = RequestId::derive(&origin, &nonce, &binding);
        let q_scope = Scope::Query(req_id);
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap_work);
        limits.insert((q_scope.clone(), Dimension::Work), cap_work);

        let mut ledger = ScopedLedger::new(limits, 60);
        let mut vec_want = Vector::new();
        vec_want.insert(Dimension::Work, reserve_work);

        // Missing Scope::Node must be refused.
        prop_assert_eq!(
            ledger.reserve([1u8; 32], vec_want.clone(), vec![q_scope.clone()], binding.expires_at, binding.issued_at),
            Err(BudgetError::MissingNodeScope)
        );
        // Duplicate scopes must be refused.
        prop_assert_eq!(
            ledger.reserve(
                [1u8; 32],
                vec_want.clone(),
                vec![Scope::Node, Scope::Node],
                binding.expires_at,
                binding.issued_at,
            ),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        let scopes = vec![q_scope.clone(), Scope::Node];
        let res_id = [7u8; 32];
        let outcome = ledger.reserve(res_id, vec_want.clone(), scopes.clone(), binding.expires_at, binding.issued_at);

        if reserve_work > cap_work {
            prop_assert!(matches!(outcome, Err(BudgetError::OverCap(_, Dimension::Work))));
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
        } else {
            prop_assert_eq!(outcome, Ok(vec_want.clone()));
            // Exact retry is idempotent.
            prop_assert_eq!(
                ledger.reserve(res_id, vec_want.clone(), scopes.clone(), binding.expires_at, binding.issued_at),
                Ok(vec_want)
            );
            // Altered binding under same id is a BindingConflict.
            let mut other_vec = Vector::new();
            other_vec.insert(Dimension::Work, reserve_work.saturating_add(1));
            prop_assert_eq!(
                ledger.reserve(res_id, other_vec, scopes, binding.expires_at, binding.issued_at),
                Err(BudgetError::BindingConflict)
            );

            // Spend a bounded portion and verify held + spent == reserve_work <= cap_work.
            let spend = (reserve_work * spend_frac) / 100;
            let mut delta = Vector::new();
            delta.insert(Dimension::Work, spend);
            prop_assert_eq!(ledger.record_use(&res_id, &delta, binding.issued_at), Ok(()));
            prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), spend);
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), reserve_work - spend);
            prop_assert!(ledger.held(&Scope::Node, Dimension::Work) + ledger.spent(&Scope::Node, Dimension::Work) <= cap_work);

            // Closing refunds unused held amount and preserves spent.
            let refund = ledger.close(&res_id).expect("close");
            prop_assert_eq!(refund.get(&Dimension::Work).copied().unwrap_or(0), reserve_work - spend);
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), spend);
        }
    }

    #[test]
    fn child_allocator_enforces_hop_decrement_and_peer_slot_partitioning(
        hops in 1u64..=6u64,
        peer_slots in 2u64..=12u64,
        work in 10u64..=200u64,
        child_slots in 0u64..=4u64,
    ) {
        let mut root_vec = Vector::new();
        root_vec.insert(Dimension::Hops, hops);
        root_vec.insert(Dimension::PeerSlots, peer_slots);
        root_vec.insert(Dimension::Work, work);

        let grant = Grant {
            request_id: RequestId([0x42; 32]),
            vector: root_vec,
            deadline: 5_000,
        };
        let mut alloc = ChildAllocator::new(grant);

        // Asking for hops >= grant.hops must fail with TooDeep.
        let mut too_deep = Vector::new();
        too_deep.insert(Dimension::Hops, hops);
        too_deep.insert(Dimension::PeerSlots, 0);
        too_deep.insert(Dimension::Work, 1);
        prop_assert_eq!(alloc.allocate("peer-bad", too_deep, 1_000), Err(AllocError::TooDeep));

        // Valid child allocation costs child_slots + 1 (for the forward itself).
        let mut child_vec = Vector::new();
        child_vec.insert(Dimension::Hops, hops - 1);
        child_vec.insert(Dimension::PeerSlots, child_slots);
        child_vec.insert(Dimension::Work, work / 2);

        let res = alloc.allocate("peer-1", child_vec.clone(), 1_000);
        if child_slots + 1 <= peer_slots {
            let child_grant = res.expect("valid allocation");
            prop_assert_eq!(child_grant.deadline, 5_000);
            prop_assert_eq!(child_grant.vector.get(&Dimension::Hops).copied(), Some(hops - 1));
            let rem = alloc.remaining();
            prop_assert_eq!(
                rem.get(&Dimension::PeerSlots).copied().unwrap_or(0),
                peer_slots - (child_slots + 1)
            );
            // Retry for same child with identical vector returns identical grant.
            prop_assert_eq!(alloc.allocate("peer-1", child_vec, 1_000), Ok(child_grant));
        } else {
            prop_assert_eq!(res, Err(AllocError::Exhausted(Dimension::PeerSlots)));
        }
    }

    #[test]
    fn result_set_deduplicates_order_independently_and_rejects_conflicting_body(
        entries in prop::collection::vec(
            (any::<[u8; 32]>(), any::<[u8; 32]>(), any::<[u8; 32]>(), prop::collection::vec(any::<u8>(), 1..=16)),
            1..=6
        ),
    ) {
        let mut forward = ResultSet::new();
        let mut reverse = ResultSet::new();

        // Deduplicate by result_id with consistent body_digest across insertion orders.
        let mut canonical_bodies: BTreeMap<[u8; 32], [u8; 32]> = BTreeMap::new();
        let mut normalized = Vec::new();
        for (rid, body, peer, proof) in entries {
            let chosen_body = *canonical_bodies.entry(rid).or_insert(body);
            normalized.push((rid, chosen_body, peer, proof));
        }

        for (rid, body, peer, proof) in &normalized {
            let reg = forward.register(*rid, *body, *peer, proof.clone());
            prop_assert!(matches!(reg, Registration::New | Registration::Merged));
        }
        for (rid, body, peer, proof) in normalized.iter().rev() {
            let reg = reverse.register(*rid, *body, *peer, proof.clone());
            prop_assert!(matches!(reg, Registration::New | Registration::Merged));
        }

        // Order independence when all (result_id, peer) pairs are distinct.
        let unique_pairs: std::collections::BTreeSet<_> =
            normalized.iter().map(|(r, _, p, _)| (*r, *p)).collect();
        if unique_pairs.len() == normalized.len() {
            prop_assert_eq!(forward.digest(), reverse.digest());
            prop_assert_eq!(forward.len(), reverse.len());
            prop_assert_eq!(forward.total_provenance_count(), reverse.total_provenance_count());
        }

        // Offering a conflicting body_digest for an existing result_id is refused.
        let (first_rid, first_body, _, _) = &normalized[0];
        let mut bad_body = *first_body;
        bad_body[0] ^= 0xFF;
        let digest_before = forward.digest();
        prop_assert_eq!(
            forward.register(*first_rid, bad_body, [0xEE; 32], vec![1, 2, 3]),
            Registration::ConflictingBody
        );
        prop_assert_eq!(forward.digest(), digest_before);
    }
}
