//! Property-based invariants for federation slices B15 (peer priority),
//! B16 (fan-out budgets and child allocation), and B17 (signed query grants)
//! (`#10229`, `#10263`, `#10249`, `#9106`, `#4406`, `#20785`).
//!
//! The slice modules are loaded by path matching the crate's slice integration
//! tests (`tests/federation_b15.rs`, `tests/federation_b16.rs`,
//! `tests/federation_b17.rs`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b20_request_identity.rs"]
#[allow(dead_code)]
mod b20_request_identity;

#[path = "../src/federation/slices/b31_peer_classes.rs"]
#[allow(dead_code)]
mod b31_peer_classes;

#[path = "../src/federation/slices/b15_peer_priority.rs"]
#[allow(dead_code)]
mod b15;

#[path = "../src/federation/slices/b16_fanout_budget.rs"]
#[allow(dead_code)]
mod b16;

#[path = "../src/federation/slices/b17_query_grants.rs"]
#[allow(dead_code)]
mod b17;

use std::collections::{BTreeMap, BTreeSet};

use b15::{Answer, Next, RemoteEntry, Search, SearchError, SkipReason, StopReason};
use b16::{AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector};
use b17::{HOP_CEILING, OriginQuery, QueryError, RelayGrant, verify_chain};
use b20_request_identity::QueryBinding;
use b31_peer_classes::{Operation, PeerClass, PeerPolicy};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

fn make_query_policy(peer_id: &str, class: PeerClass) -> PeerPolicy {
    let mut ops = BTreeSet::new();
    ops.insert(Operation::AcceptData);
    ops.insert(Operation::SendData);
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class,
        operations: ops,
        relay_granted: false,
        scope: "scope-1".to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn b15_plan_determinism_skip_reasons_and_local_first_search(
        req_id in any::<[u8; 32]>(),
        prio_a in 0u32..=100u32,
        prio_b in 0u32..=100u32,
        now in 100u64..=10_000u64,
    ) {
        let remotes = vec![
            RemoteEntry { peer_id: "p-a".to_owned(), priority: prio_a },
            RemoteEntry { peer_id: "p-a".to_owned(), priority: prio_a },
            RemoteEntry { peer_id: "p-b".to_owned(), priority: prio_b },
            RemoteEntry { peer_id: "p-disabled".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "p-sendonly".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "p-nopolicy".to_owned(), priority: 0 },
        ];

        let mut policies = BTreeMap::new();
        policies.insert("p-a".to_owned(), make_query_policy("p-a", PeerClass::FullyTrusted));
        policies.insert("p-b".to_owned(), make_query_policy("p-b", PeerClass::AcceptSignedFrom));
        policies.insert("p-disabled".to_owned(), make_query_policy("p-disabled", PeerClass::FullyTrusted));
        policies.insert("p-sendonly".to_owned(), make_query_policy("p-sendonly", PeerClass::SendOnly));

        let mut disabled = BTreeSet::new();
        disabled.insert("p-disabled".to_owned());

        let plan1 = b15::plan(b20_request_identity::RequestId(req_id), &remotes, &policies, &disabled, None, now);
        let plan2 = b15::plan(b20_request_identity::RequestId(req_id), &remotes, &policies, &disabled, None, now);
        prop_assert_eq!(plan1.order.clone(), plan2.order);
        prop_assert_eq!(plan1.skipped.clone(), plan2.skipped);
        prop_assert_eq!(plan1.order.len(), 2);

        // Priority ordering: lower priority value is asked earlier; ties break by list order.
        if prio_b < prio_a {
            prop_assert_eq!(plan1.order.as_slice(), &["p-b", "p-a"]);
        } else {
            prop_assert_eq!(plan1.order.as_slice(), &["p-a", "p-b"]);
        }

        prop_assert!(plan1.skipped.contains(&("p-a".to_owned(), SkipReason::DuplicateEntry)));
        prop_assert!(plan1.skipped.contains(&("p-disabled".to_owned(), SkipReason::Disabled)));
        prop_assert!(plan1.skipped.contains(&("p-sendonly".to_owned(), SkipReason::ClassForbidsQuery)));
        prop_assert!(plan1.skipped.contains(&("p-nopolicy".to_owned(), SkipReason::NoPolicy)));

        // Search enforces local-first and continues after one remote's NotFound.
        let mut search = Search::new(plan1, 5, true, now.saturating_add(500));
        prop_assert_eq!(search.next(now), Err(SearchError::LocalNotFirst));
        search.record_local(Answer::NotFound).expect("local records");
        prop_assert_eq!(search.record_local(Answer::NotFound), Err(SearchError::LocalAlreadyAnswered));

        let first = match search.next(now).expect("first remote") {
            Next::Ask(peer) => peer,
            Next::Stop(reason) => { prop_assert!(false, "unexpected stop {reason:?}"); String::new() },
        };
        search.record_remote(&first, Answer::NotFound).expect("first remote answers");

        let second = match search.next(now).expect("second remote") {
            Next::Ask(peer) => peer,
            Next::Stop(reason) => { prop_assert!(false, "unexpected stop {reason:?}"); String::new() },
        };
        prop_assert_ne!(first, second.clone());
        search.record_remote(&second, Answer::NotFound).expect("second remote answers");
        prop_assert_eq!(search.next(now), Ok(Next::Stop(StopReason::Exhausted)));
    }

    #[test]
    fn b16_scoped_ledger_conservation_and_child_allocator_depth_bounds(
        req_id in any::<[u8; 32]>(),
        res_id in any::<[u8; 32]>(),
        cap_slots in 2u64..=50u64,
        reserve_slots in 1u64..=50u64,
        parent_hops in 1u64..=6u64,
        now in 100u64..=10_000u64,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::PeerSlots), cap_slots);
        limits.insert((Scope::Query(b20_request_identity::RequestId(req_id)), Dimension::PeerSlots), cap_slots);
        let mut ledger = ScopedLedger::new(limits, 60);

        let mut vec_req = Vector::new();
        vec_req.insert(Dimension::PeerSlots, reserve_slots);

        // Missing Scope::Node fails closed.
        prop_assert_eq!(
            ledger.reserve(res_id, vec_req.clone(), vec![Scope::Query(b20_request_identity::RequestId(req_id))], now + 100, now),
            Err(BudgetError::MissingNodeScope)
        );

        // Duplicate scope fails closed.
        prop_assert_eq!(
            ledger.reserve(res_id, vec_req.clone(), vec![Scope::Node, Scope::Node], now + 100, now),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        let scopes = vec![Scope::Node, Scope::Query(b20_request_identity::RequestId(req_id))];
        if reserve_slots > cap_slots {
            prop_assert!(matches!(
                ledger.reserve(res_id, vec_req, scopes, now + 100, now),
                Err(BudgetError::OverCap(_, Dimension::PeerSlots))
            ));
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);
            prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::PeerSlots), 0);
        } else {
            let granted = ledger
                .reserve(res_id, vec_req, scopes, now + 100, now)
                .expect("within-cap reservation succeeds");
            prop_assert_eq!(granted.get(&Dimension::PeerSlots).copied(), Some(reserve_slots));
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), reserve_slots);

            let used = reserve_slots / 2;
            let mut use_vec = Vector::new();
            use_vec.insert(Dimension::PeerSlots, used);
            ledger.record_use(&res_id, &use_vec, now).expect("valid use records");
            prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::PeerSlots), used);
            prop_assert!(
                ledger.held(&Scope::Node, Dimension::PeerSlots)
                    + ledger.spent(&Scope::Node, Dimension::PeerSlots)
                    <= cap_slots
            );

            let refunded = ledger.close(&res_id).expect("close refunds unused");
            prop_assert_eq!(
                refunded.get(&Dimension::PeerSlots).copied().unwrap_or(0),
                reserve_slots - used
            );
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);
            prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::PeerSlots), used);
        }

        // ChildAllocator enforces strict hop decrease and PeerSlots conservation.
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, parent_hops);
        grant_vec.insert(Dimension::PeerSlots, cap_slots);
        let mut alloc = ChildAllocator::new(Grant {
            request_id: b20_request_identity::RequestId(req_id),
            vector: grant_vec,
            deadline: now + 100,
        });

        let mut too_deep = Vector::new();
        too_deep.insert(Dimension::Hops, parent_hops);
        too_deep.insert(Dimension::PeerSlots, 1);
        prop_assert_eq!(alloc.allocate("child-deep", too_deep, now), Err(AllocError::TooDeep));

        let mut valid_child = Vector::new();
        valid_child.insert(Dimension::Hops, parent_hops - 1);
        valid_child.insert(Dimension::PeerSlots, 1);
        let child_grant = alloc
            .allocate("child-ok", valid_child, now)
            .expect("valid child allocation succeeds");
        prop_assert_eq!(child_grant.vector.get(&Dimension::Hops).copied(), Some(parent_hops - 1));
        // Allocation deducts the child's PeerSlots (1) plus the +1
        // forward slot, so cap_slots - 2 remain.
        prop_assert_eq!(
            alloc.remaining().get(&Dimension::PeerSlots).copied(),
            Some(cap_slots - 2)
        );
    }

    #[test]
    fn b17_origin_query_and_grant_chain_hop_and_tamper_guards(
        origin_seed in 1u8..=50u8,
        relay_a_seed in 51u8..=100u8,
        relay_b_seed in 101u8..=150u8,
        child_seed in 151u8..=200u8,
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        // A 1-grant chain needs initial_max_hops >= 2 (verify_chain
        // refuses hop_index >= max_hops).
        max_hops in 2u32..=HOP_CEILING,
        issued_at in 100u64..=10_000u64,
        sig_idx in 0usize..64usize,
        flip_mask in 1u8..=255u8,
    ) {
        let origin_key = SigningKey::from_bytes(&[origin_seed; 32]);
        let relay_a_key = SigningKey::from_bytes(&[relay_a_seed; 32]);
        let relay_b_key = SigningKey::from_bytes(&[relay_b_seed; 32]);
        let child_key = SigningKey::from_bytes(&[child_seed; 32]);

        let expires_at = issued_at.saturating_add(600);
        let binding = QueryBinding {
            query_digest,
            scope: b"scope/test".to_vec(),
            issued_at,
            expires_at,
            initial_max_hops: max_hops,
        };

        let query = OriginQuery::sign(&origin_key, nonce, binding.clone());
        prop_assert_eq!(query.verify(issued_at), Ok(()));
        prop_assert_eq!(query.verify(expires_at), Err(QueryError::Expired));

        // Signature tampering fails closed.
        let mut tampered = query.clone();
        tampered.signature[sig_idx] ^= flip_mask;
        prop_assert_eq!(tampered.verify(issued_at), Err(QueryError::BadSignature));

        // Zero or over-ceiling hop bounds fail closed.
        let mut zero_hops = binding.clone();
        zero_hops.initial_max_hops = 0;
        prop_assert_eq!(
            OriginQuery::sign(&origin_key, nonce, zero_hops).verify(issued_at),
            Err(QueryError::HopBound)
        );

        let mut over_hops = binding;
        over_hops.initial_max_hops = HOP_CEILING + 1;
        prop_assert_eq!(
            OriginQuery::sign(&origin_key, nonce, over_hops).verify(issued_at),
            Err(QueryError::HopBound)
        );

        // Single-hop grant chain verifies and decrements remaining_hops by 1.
        let g1 = RelayGrant::issue(
            &relay_a_key,
            &query,
            None,
            relay_b_key.verifying_key().to_bytes(),
            expires_at,
        );
        let path1 = verify_chain(&query, &[g1.clone()], issued_at).expect("1-hop chain verifies");
        // Production remaining_hops = max_hops - (depth + 1).
        prop_assert_eq!(path1.remaining_hops, max_hops - 2);
        prop_assert_eq!(path1.holder, Some(relay_b_key.verifying_key().to_bytes()));

        // Two-hop grant chain verifies iff max_hops >= 3, and fails below that.
        let g2 = RelayGrant::issue(
            &relay_b_key,
            &query,
            Some(&g1),
            child_key.verifying_key().to_bytes(),
            expires_at,
        );
        let res2 = verify_chain(&query, &[g1, g2], issued_at);
        if max_hops >= 3 {
            let path2 = res2.expect("2-hop chain verifies when max_hops >= 3");
            prop_assert_eq!(path2.remaining_hops, max_hops - 3);
            prop_assert_eq!(path2.holder, Some(child_key.verifying_key().to_bytes()));
        } else {
            prop_assert!(res2.is_err());
        }
    }
}
