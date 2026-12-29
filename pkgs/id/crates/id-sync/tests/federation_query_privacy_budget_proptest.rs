//! Property-based tests for federation query privacy, fanout budget,
//! request identity deduplication, and loop-inform verification
//! (`b16_fanout_budget`, `b18_query_privacy`, `b20_request_identity`,
//! `b22_loop_inform`).
//!
//! Covers budget conservation and hop-decrement invariants, privacy field
//! minimization and gate enforcement, request identity binding/dedup
//! transitions, and signed loop/duplicate notice verification.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeKind, verify_notice,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn peer_id(seed: u8) -> [u8; 32] {
    signing_key(seed).verifying_key().to_bytes()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `ScopedLedger` preserves cap bounds across reserve, use, and close,
    /// enforces `MissingNodeScope` / `DuplicateScope` / `OverReservation`,
    /// and restores held headroom on close.
    #[test]
    fn scoped_ledger_reserve_use_close_conserves_bounds(
        node_cap in 10u64..1_000,
        req_cap in 10u64..1_000,
        reserve_amt in 1u64..500,
        use_amt in 0u64..500,
        id_seed in any::<u8>(),
    ) {
        let req_scope = Scope::Requester("alice".to_owned());
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), node_cap);
        limits.insert((req_scope.clone(), Dimension::Work), req_cap);
        let mut ledger = ScopedLedger::new(limits, 60);

        let mut vec = Vector::new();
        vec.insert(Dimension::Work, reserve_amt);
        let res_id = [id_seed; 32];

        // Missing Scope::Node must be rejected without mutating held state.
        prop_assert_eq!(
            ledger.reserve(res_id, vec.clone(), vec![req_scope.clone()], 1_000, 100),
            Err(BudgetError::MissingNodeScope)
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);

        // Duplicate scope must be rejected.
        prop_assert_eq!(
            ledger.reserve(
                res_id,
                vec.clone(),
                vec![Scope::Node, Scope::Node],
                1_000,
                100,
            ),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        let scopes = vec![Scope::Node, req_scope.clone()];
        let effective_cap = node_cap.min(req_cap);
        let res = ledger.reserve(res_id, vec.clone(), scopes, 1_000, 100);
        if reserve_amt > effective_cap {
            prop_assert!(matches!(res, Err(BudgetError::OverCap(_, Dimension::Work))));
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
            prop_assert!(!ledger.is_open(&res_id));
        } else {
            prop_assert!(res.is_ok());
            prop_assert!(ledger.is_open(&res_id));
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), reserve_amt);
            prop_assert_eq!(ledger.held(&req_scope, Dimension::Work), reserve_amt);

            let mut delta = Vector::new();
            delta.insert(Dimension::Work, use_amt);
            let use_res = ledger.record_use(&res_id, &delta, 200);
            if use_amt > reserve_amt {
                prop_assert_eq!(use_res, Err(BudgetError::OverReservation(Dimension::Work)));
                prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
            } else {
                prop_assert_eq!(use_res, Ok(()));
                prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), use_amt);
            }

            let closed = ledger.close(&res_id);
            prop_assert!(closed.is_ok());
            prop_assert!(!ledger.is_open(&res_id));
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
            prop_assert_eq!(ledger.held(&req_scope, Dimension::Work), 0);
        }
    }

    /// `ChildAllocator` enforces strictly decreasing hops, prevents over-allocation
    /// across children, and conserves non-hop budget dimensions.
    #[test]
    fn child_allocator_conserves_budget_and_decrements_hops(
        parent_hops in 0u64..8,
        parent_work in 1u64..1_000,
        child_a_work in 0u64..600,
        child_b_work in 0u64..600,
        child_a_hops in 0u64..8,
        req_seed in any::<u8>(),
    ) {
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, parent_hops);
        grant_vec.insert(Dimension::Work, parent_work);
        // ChildAllocator charges 1 PeerSlot per forward and refuses
        // dimensions the grant does not carry; carry ample PeerSlots.
        grant_vec.insert(Dimension::PeerSlots, 8);
        let grant = Grant {
            request_id: RequestId([req_seed; 32]),
            vector: grant_vec,
            deadline: 1_000,
        };
        let mut alloc = ChildAllocator::new(grant);

        let mut req_a = Vector::new();
        req_a.insert(Dimension::Hops, child_a_hops);
        req_a.insert(Dimension::Work, child_a_work);

        let res_a = alloc.allocate("peer-a", req_a, 500);
        if parent_hops == 0 {
            prop_assert_eq!(res_a, Err(AllocError::NoHopsLeft));
        } else if child_a_hops >= parent_hops {
            prop_assert_eq!(res_a, Err(AllocError::TooDeep));
        } else if child_a_work > parent_work {
            prop_assert_eq!(res_a, Err(AllocError::Exhausted(Dimension::Work)));
        } else {
            prop_assert!(res_a.is_ok());
            let rem_after_a = alloc.remaining();
            prop_assert_eq!(
                rem_after_a.get(&Dimension::Work).copied().unwrap_or(0) + child_a_work,
                parent_work
            );

            // Second child allocation respects remaining work budget.
            let mut req_b = Vector::new();
            req_b.insert(Dimension::Hops, parent_hops - 1);
            req_b.insert(Dimension::Work, child_b_work);
            let res_b = alloc.allocate("peer-b", req_b, 500);
            if child_a_work + child_b_work > parent_work {
                prop_assert_eq!(res_b, Err(AllocError::Exhausted(Dimension::Work)));
            } else {
                prop_assert!(res_b.is_ok());
                let rem_after_b = alloc.remaining();
                prop_assert_eq!(
                    rem_after_b.get(&Dimension::Work).copied().unwrap_or(0)
                        + child_a_work
                        + child_b_work,
                    parent_work
                );
            }
        }
    }

    /// `PrivacyPolicy`, `release`, and `Gate` enforce required fields,
    /// retention ceilings, recipient partitioning, and disclosure immutability.
    #[test]
    fn privacy_policy_release_and_gate_enforce_minimization(
        retention_secs in 0u64..=(MAX_RETENTION_SECS + 100),
        include_origin in any::<bool>(),
        include_limit in any::<bool>(),
        include_deadline in any::<bool>(),
        relay in any::<bool>(),
        now in 100u64..1_200,
    ) {
        let p_allowed = peer_id(2);
        let p_denied = peer_id(3);

        let mut fields = BTreeSet::new();
        fields.insert(Field::Terms);
        fields.insert(Field::Scope);
        if include_origin {
            fields.insert(Field::Origin);
        }
        if include_limit {
            fields.insert(Field::Limit);
        }
        if include_deadline {
            fields.insert(Field::Deadline);
        }

        let all_disclosed = fields.len() == Field::ALL.len();
        let decision = if all_disclosed {
            Decision::Accepted
        } else {
            Decision::Mitigated
        };

        let mut recipients = BTreeSet::new();
        recipients.insert(p_allowed);

        let disclose = Disclose {
            recipients,
            fields: fields.clone(),
            retention_secs,
            relay,
            decision,
        };
        let mut scopes = BTreeMap::new();
        scopes.insert(b"public".to_vec(), ScopePolicy::Disclose(disclose));
        scopes.insert(b"private".to_vec(), ScopePolicy::LocalOnly);

        let policy_res = PrivacyPolicy::new(scopes);
        if retention_secs == 0 {
            prop_assert!(matches!(policy_res, Err(PolicyError::ZeroRetention { .. })), "expected ZeroRetention");
            return Ok(());
        }
        if retention_secs > MAX_RETENTION_SECS {
            prop_assert!(matches!(
                policy_res,
                Err(PolicyError::RetentionAboveCeiling { .. })
            ), "expected RetentionAboveCeiling");
            return Ok(());
        }
        if relay && !include_origin {
            prop_assert!(matches!(policy_res, Err(PolicyError::RelayNeedsOrigin { .. })), "expected RelayNeedsOrigin");
            return Ok(());
        }

        let policy = policy_res.unwrap();
        let query = Query {
            request_id: RequestId([0x42; 32]),
            origin: peer_id(1),
            scope: b"public".to_vec(),
            terms: b"rust".to_vec(),
            limit: Some(25),
            expires_at: 1_000,
        };

        let rel_res = release(&policy, &query, &[p_allowed, p_denied], now);
        if now >= query.expires_at {
            prop_assert_eq!(rel_res, Err(ReleaseError::Expired));
        } else {
            let rel = rel_res.unwrap();
            prop_assert!(rel.sends.contains_key(&p_allowed));
            prop_assert_eq!(rel.withheld.get(&p_denied), Some(&Withheld::NotAuthorized));
            let disc = &rel.sends[&p_allowed];
            prop_assert_eq!(disc.fields(), fields);
            prop_assert_eq!(disc.origin.is_some(), include_origin);
            prop_assert_eq!(disc.limit.is_some(), include_limit);
            prop_assert_eq!(disc.deadline.is_some(), include_deadline);

            let mut gate = Gate::new();
            gate.admit(&rel);
            prop_assert_eq!(gate.send(p_denied, disc, now), Err(GateError::NotReleased));
            prop_assert_eq!(gate.send(p_allowed, disc, now), Ok(()));
            prop_assert_eq!(gate.sent().len(), 1);
        }
    }

    /// `RequestIdentity`, `DedupLedger`, and `LoopInformer` enforce deterministic
    /// request ID derivation, duplicate completion caching, and verified loop notices.
    #[test]
    fn request_identity_dedup_and_loop_informer_invariants(
        nonce_byte in any::<u8>(),
        digest_byte in any::<u8>(),
        outcome_byte in any::<u8>(),
        // The loop probe below builds a 2-grant chain; production
        // verify_chain refuses hop_index >= initial_max_hops, so the loop
        // chain needs initial_max_hops >= 3 to reach loop detection.
        max_hops in 3u32..6,
    ) {
        let origin_key = signing_key(1);
        let origin = origin_key.verifying_key().to_bytes();
        let nonce = [nonce_byte; 32];
        let binding = QueryBinding {
            query_digest: [digest_byte; 32],
            scope: b"world".to_vec(),
            issued_at: 100,
            expires_at: 1_000,
            initial_max_hops: max_hops,
        };

        let id_a = RequestIdentity::new(origin, nonce, binding.clone());
        let id_b = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert_eq!(id_a.id, id_b.id);
        prop_assert!(id_a.binding_is_valid());

        let mut ledger = DedupLedger::new(16, 60);
        prop_assert_eq!(ledger.observe(&id_a, 200), Classification::New);
        prop_assert_eq!(ledger.observe(&id_a, 250), Classification::DuplicateInFlight);

        let outcome = [outcome_byte; 32];
        prop_assert_eq!(ledger.complete(&id_a, outcome), Ok(()));
        prop_assert_eq!(ledger.observe(&id_a, 300), Classification::DuplicateCompleted);
        prop_assert_eq!(ledger.cached_outcome(&id_a.id), Some(outcome));

        // Completing with a different outcome must be refused.
        let other_outcome = [outcome_byte.wrapping_add(1); 32];
        prop_assert_eq!(
            ledger.complete(&id_a, other_outcome),
            Err(DedupError::OutcomeConflict)
        );
        prop_assert_eq!(ledger.cached_outcome(&id_a.id), Some(outcome));

        // LoopInformer: origin -> peer 2 -> peer 3 -> peer 2 triggers a verified Loop notice.
        let q = OriginQuery::sign(&origin_key, nonce, binding);
        let k2 = signing_key(2);
        let k3 = signing_key(3);
        let p2 = k2.verifying_key().to_bytes();
        let p3 = k3.verifying_key().to_bytes();

        let g1 = RelayGrant::issue(&k2, &q, None, p3, 900);
        let g2 = RelayGrant::issue(&k3, &q, Some(&g1), p2, 900);

        let mut informer = LoopInformer::new(k2, 16, 60);
        prop_assert!(matches!(informer.arrive(&q, &[], true, 200), Arrival::Run));
        match informer.arrive(&q, &[g1, g2], false, 250) {
            Arrival::Loop { notice } => {
                prop_assert_eq!(notice.kind, NoticeKind::Loop);
                prop_assert_eq!(verify_notice(&q, &notice), Ok(()));
            }
            other => prop_assert!(false, "expected Arrival::Loop, got {other:?}"),
        }
    }
}
