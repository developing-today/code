//! Cross-module property-based tests for `federation::slices::b16_fanout_budget`,
//! `federation::slices::b17_query_grants`, and `federation::slices::b18_query_privacy`.
//!
//! Producer batch `20261223-192305` (Rank #3, seed `661b42de80b378cc`).
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b17_query_grants::{
    ChainError, HOP_CEILING, OriginQuery, RelayGrant, verify_chain,
};
use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, PrivacyPolicy, Query, ReleaseError, ScopePolicy,
    Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{QueryBinding, RequestId};
use proptest::prelude::*;

fn vec_budget(hops: u64, peers: u64, work: u64, bytes: u64) -> Vector {
    let mut v = Vector::new();
    v.insert(Dimension::Hops, hops);
    v.insert(Dimension::PeerSlots, peers);
    v.insert(Dimension::Work, work);
    v.insert(Dimension::Bytes, bytes);
    v
}

proptest! {
    #[test]
    fn b16_scoped_ledger_reserve_record_use_close_and_idempotency(
        res_id in any::<[u8; 32]>(),
        req_id in any::<[u8; 32]>(),
        limit_work in 20u64..200,
        want_work in 1u64..20,
        use_frac in 0u64..100,
        now in 10u64..500,
        ttl in 10u64..200,
    ) {
        let q_scope = Scope::Query(RequestId(req_id));
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), limit_work);
        limits.insert((q_scope.clone(), Dimension::Work), limit_work);

        let mut ledger = ScopedLedger::new(limits, 30);
        let mut want = Vector::new();
        want.insert(Dimension::Work, want_work);

        prop_assert_eq!(
            ledger.reserve(res_id, want.clone(), vec![q_scope.clone()], now + ttl, now),
            Err(BudgetError::MissingNodeScope)
        );
        prop_assert_eq!(
            ledger.reserve(
                res_id,
                want.clone(),
                vec![Scope::Node, Scope::Node],
                now + ttl,
                now,
            ),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        let scopes = vec![Scope::Node, q_scope.clone()];
        let reserved = ledger
            .reserve(res_id, want.clone(), scopes.clone(), now + ttl, now)
            .expect("reservation succeeds");
        prop_assert_eq!(reserved, want.clone());
        prop_assert!(ledger.is_open(&res_id));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want_work);

        // Idempotent retry with identical binding succeeds.
        prop_assert_eq!(
            ledger.reserve(res_id, want.clone(), scopes.clone(), now + ttl, now),
            Ok(want)
        );

        // Different vector under same id triggers BindingConflict.
        let mut conflict = Vector::new();
        conflict.insert(Dimension::Work, want_work + 1);
        prop_assert_eq!(
            ledger.reserve(res_id, conflict, scopes, now + ttl, now),
            Err(BudgetError::BindingConflict)
        );

        let used_work = want_work * use_frac / 100;
        let mut delta = Vector::new();
        delta.insert(Dimension::Work, used_work);
        prop_assert_eq!(ledger.record_use(&res_id, &delta, now), Ok(()));

        // Production ScopedLedger::close returns the REFUND (unused held
        // amounts), not the spent total (b16 close:283).
        let closed = ledger.close(&res_id).expect("close succeeds");
        prop_assert_eq!(closed.get(&Dimension::Work).copied().unwrap_or(0), want_work - used_work);
        prop_assert!(!ledger.is_open(&res_id));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), used_work);
        prop_assert_eq!(ledger.spent(&q_scope, Dimension::Work), used_work);
    }

    #[test]
    fn b16_child_allocator_depth_decrement_and_budget_conservation(
        req_id in any::<[u8; 32]>(),
        hops in 2u64..8,
        peers in 2u64..20,
        work in 10u64..200,
        bytes in 100u64..2000,
        now in 10u64..500,
    ) {
        let deadline = now + 100;
        let grant = Grant {
            request_id: RequestId(req_id),
            vector: vec_budget(hops, peers, work, bytes),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);

        // Child cannot request >= parent hops.
        let too_deep = vec_budget(hops, 1, 1, 1);
        prop_assert_eq!(
            alloc.allocate("child-bad", too_deep, now),
            Err(AllocError::TooDeep)
        );

        let c1_work = work / 2;
        let c1_bytes = bytes / 2;
        let c1_vec = vec_budget(hops - 1, 1, c1_work, c1_bytes);
        let child_grant = alloc
            .allocate("child-1", c1_vec.clone(), now)
            .expect("child allocation succeeds");
        prop_assert_eq!(child_grant.deadline, deadline);
        prop_assert_eq!(child_grant.vector, c1_vec);
        prop_assert!(alloc.children().contains_key("child-1"));

        let local_work = work - c1_work;
        let mut local_delta = Vector::new();
        local_delta.insert(Dimension::Work, local_work);
        prop_assert_eq!(alloc.consume(&local_delta, now), Ok(()));

        let rem = alloc.remaining();
        prop_assert_eq!(rem.get(&Dimension::Work).copied().unwrap_or(0), 0);
        // Allocation deducts the child's own PeerSlots (1) plus the +1
        // forward slot, so peers - 2 remain.
        prop_assert_eq!(rem.get(&Dimension::PeerSlots).copied().unwrap_or(0), peers - 2);
        prop_assert_eq!(rem.get(&Dimension::Bytes).copied().unwrap_or(0), bytes - c1_bytes);

        // At or after deadline, allocation fails with Expired.
        let after = vec_budget(hops - 1, 1, 0, 1);
        prop_assert_eq!(alloc.allocate("child-late", after, deadline), Err(AllocError::Expired));
    }

    #[test]
    fn b17_origin_query_and_relay_grant_chain_verification(
        origin_seed in any::<[u8; 32]>(),
        relay1_seed in any::<[u8; 32]>(),
        relay2_seed in any::<[u8; 32]>(),
        responder_key in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..16),
        now in 100u64..1000,
        // A 2-grant chain needs initial_max_hops >= 3 (verify_chain refuses
        // hop_index >= max_hops).
        max_hops in 3u32..=HOP_CEILING,
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let relay1_sk = SigningKey::from_bytes(&relay1_seed);
        let relay2_sk = SigningKey::from_bytes(&relay2_seed);

        let binding = QueryBinding {
            query_digest,
            scope,
            issued_at: now - 10,
            expires_at: now + 100,
            initial_max_hops: max_hops,
        };
        let query = OriginQuery::sign(&origin_sk, nonce, binding);
        prop_assert_eq!(query.verify(now), Ok(()));

        let g1 = RelayGrant::issue(
            &relay1_sk,
            &query,
            None,
            relay2_sk.verifying_key().to_bytes(),
            now + 80,
        );
        let g2 = RelayGrant::issue(
            &relay2_sk,
            &query,
            Some(&g1),
            responder_key,
            now + 60,
        );

        let path = verify_chain(&query, &[g1.clone(), g2.clone()], now)
            .expect("valid 2-hop relay grant chain verifies");
        prop_assert!(path.visits(&relay1_sk.verifying_key().to_bytes()));
        prop_assert!(path.visits(&relay2_sk.verifying_key().to_bytes()));

        // Tampering with grant signature breaks verification.
        let mut bad_g2 = g2;
        bad_g2.signature[0] ^= 0xFF;
        prop_assert!(matches!(
            verify_chain(&query, &[g1, bad_g2], now),
            Err(ChainError::BadSignature { index: 1 })
        ), "expected BadSignature");
    }

    #[test]
    fn b18_privacy_policy_release_gate_and_b16_b17_request_id_bridge(
        origin_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        peer_allowed in any::<[u8; 32]>(),
        peer_denied in any::<[u8; 32]>(),
        terms in prop::collection::vec(any::<u8>(), 1..24),
        now in 100u64..1000,
    ) {
        prop_assume!(peer_allowed != peer_denied);

        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let scope_open = b"public-scope".to_vec();
        let scope_local = b"private-scope".to_vec();

        let binding = QueryBinding {
            query_digest,
            scope: scope_open.clone(),
            issued_at: now - 5,
            expires_at: now + 120,
            initial_max_hops: 2,
        };
        let origin_query = OriginQuery::sign(&origin_sk, nonce, binding);

        let mut recipients = BTreeSet::new();
        recipients.insert(peer_allowed);
        let mut fields = BTreeSet::new();
        fields.insert(Field::Terms);
        fields.insert(Field::Scope);
        fields.insert(Field::Limit);

        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope_open.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients,
                fields,
                retention_secs: 60,
                relay: false,
                decision: Decision::Mitigated,
            }),
        );
        scopes.insert(scope_local.clone(), ScopePolicy::LocalOnly);

        let policy = PrivacyPolicy::new(scopes).expect("valid privacy policy");
        let query = Query {
            request_id: origin_query.request_id,
            origin: origin_query.origin,
            scope: scope_open,
            terms: terms.clone(),
            limit: Some(10),
            expires_at: now + 120,
        };

        let rel = release(&policy, &query, &[peer_allowed, peer_denied], now)
            .expect("release evaluates");
        prop_assert!(rel.recipients().contains(&peer_allowed));
        prop_assert!(!rel.recipients().contains(&peer_denied));
        prop_assert_eq!(rel.withheld.get(&peer_denied), Some(&Withheld::NotAuthorized));

        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);
        let disc = rel.sends.get(&peer_allowed).expect("allowed disclosure present");
        prop_assert_eq!(gate.send(peer_allowed, disc, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);
        prop_assert_eq!(
            gate.send(peer_denied, disc, now),
            Err(GateError::NotReleased)
        );

        // LocalOnly scope withholds all candidates.
        let local_query = Query {
            scope: scope_local,
            ..query.clone()
        };
        let local_rel = release(&policy, &local_query, &[peer_allowed], now)
            .expect("local-only release evaluates");
        prop_assert!(local_rel.sends.is_empty());
        prop_assert_eq!(local_rel.withheld.get(&peer_allowed), Some(&Withheld::LocalOnly));

        // Expired query is rejected by release.
        prop_assert_eq!(
            release(&policy, &query, &[peer_allowed], now + 120),
            Err(ReleaseError::Expired)
        );

        // Cross-module bridge: same B17 RequestId scopes a B16 reservation.
        let q_scope = Scope::Query(origin_query.request_id);
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::PeerSlots), 4);
        limits.insert((q_scope.clone(), Dimension::PeerSlots), 2);
        let mut ledger = ScopedLedger::new(limits, 10);
        let mut want = Vector::new();
        want.insert(Dimension::PeerSlots, 1);
        prop_assert!(
            ledger
                .reserve(origin_query.request_id.0, want, vec![Scope::Node, q_scope], now + 120, now)
                .is_ok()
        );
    }
}
