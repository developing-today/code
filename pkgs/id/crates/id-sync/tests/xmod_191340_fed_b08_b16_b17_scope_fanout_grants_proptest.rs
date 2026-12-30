//! Cross-module property-based tests for `b08_sync_scope`, `b16_fanout_budget`,
//! and `b17_query_grants` (`id-sync` audit batch `20261223-191340`).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b08_sync_scope::{
    DivergenceKind, ScopedRecord, SyncScopeConfig, plan_exchange,
};
use id_sync::federation::slices::b16_fanout_budget::{
    BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, OriginQuery, QueryError, RelayGrant,
    RelayedResponse, ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::{PeerKey, QueryBinding};
use id_sync::federation::slices::b31_peer_classes::{
    GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn peer_policy(peer_id: &str, scope: &str, class: PeerClass) -> PeerPolicy {
    let mut operations = BTreeSet::new();
    operations.insert(Operation::AcceptData);
    operations.insert(Operation::SendData);
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class,
        operations,
        relay_granted: false,
        scope: scope.to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

fn budget_vec(hops: u64, slots: u64, work: u64, bytes: u64) -> Vector {
    let mut v = Vector::new();
    v.insert(Dimension::Hops, hops);
    v.insert(Dimension::PeerSlots, slots);
    v.insert(Dimension::Work, work);
    v.insert(Dimension::Bytes, bytes);
    v
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `OriginQuery` scope bytes bind into `ScopedLedger`'s `Scope::Query(request_id)`
    /// reservation, `ChildAllocator` conserves `Work`/`Bytes` while decrementing `Hops`,
    /// and `verify_chain` reports exact `remaining_hops` before `close` releases held budget.
    #[test]
    fn origin_query_binds_sync_scope_into_scoped_ledger_and_grant_chain(
        origin_seed in any::<[u8; 32]>(),
        relay1_seed in any::<[u8; 32]>(),
        relay2_seed in any::<[u8; 32]>(),
        responder_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope_suffix in "[a-z0-9]{1,12}",
        issued_at in 100u64..10_000u64,
        ttl in 10u64..5_000u64,
        // A 2-grant chain needs initial_max_hops >= 3: verify_chain
        // refuses hop_index >= max_hops (b17:443).
        max_hops in 3u32..=HOP_CEILING,
        work_total in 20u64..1_000u64,
        bytes_total in 200u64..10_000u64,
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let relay1_sk = SigningKey::from_bytes(&relay1_seed);
        let relay2_sk = SigningKey::from_bytes(&relay2_seed);
        let responder_sk = SigningKey::from_bytes(&responder_seed);

        let r1_pk: PeerKey = relay1_sk.verifying_key().to_bytes();
        let r2_pk: PeerKey = relay2_sk.verifying_key().to_bytes();
        let resp_pk: PeerKey = responder_sk.verifying_key().to_bytes();
        prop_assume!(r1_pk != r2_pk && r2_pk != resp_pk && r1_pk != resp_pk);

        let scope_str = format!("scope-{scope_suffix}");
        let expires_at = issued_at + ttl;
        let now = issued_at + (ttl / 2);

        let binding = QueryBinding {
            query_digest,
            scope: scope_str.as_bytes().to_vec(),
            issued_at,
            expires_at,
            initial_max_hops: max_hops,
        };
        let query = OriginQuery::sign(&origin_sk, nonce, binding);
        prop_assert!(query.verify(now).is_ok());

        // Issue a 2-hop relay grant chain: r1 -> r2 -> resp.
        let g1 = RelayGrant::issue(&relay1_sk, &query, None, r2_pk, expires_at);
        let g2 = RelayGrant::issue(&relay2_sk, &query, Some(&g1), resp_pk, expires_at);
        let chain = vec![g1, g2];

        let path = verify_chain(&query, &chain, now)
            .map_err(|e| TestCaseError::fail(format!("verify_chain failed: {e:?}")))?;
        prop_assert_eq!(path.relays, vec![r1_pk, r2_pk]);
        prop_assert_eq!(path.holder, Some(resp_pk));
        // Production verify_chain: remaining = max_hops - (depth + 1); depth 2.
        prop_assert_eq!(path.remaining_hops, max_hops.saturating_sub(3));

        // Bind the same RequestId into b16 ScopedLedger and ChildAllocator.
        let q_scope = Scope::Query(query.request_id);
        let mut limits = BTreeMap::new();
        for sc in [Scope::Node, q_scope.clone()] {
            limits.insert((sc.clone(), Dimension::Hops), u64::from(max_hops));
            limits.insert((sc.clone(), Dimension::PeerSlots), 8);
            limits.insert((sc.clone(), Dimension::Work), work_total);
            limits.insert((sc, Dimension::Bytes), bytes_total);
        }
        let mut ledger = ScopedLedger::new(limits, 30);
        let req_vec = budget_vec(u64::from(max_hops), 4, work_total, bytes_total);
        let res_id = query.request_id.0;

        let reserved = ledger
            .reserve(res_id, req_vec.clone(), vec![Scope::Node, q_scope.clone()], expires_at, now)
            .map_err(|e| TestCaseError::fail(format!("reserve failed: {e:?}")))?;
        prop_assert_eq!(reserved, req_vec);
        prop_assert_eq!(ledger.held(&q_scope, Dimension::Work), work_total);

        let mut alloc = ChildAllocator::new(Grant {
            request_id: query.request_id,
            vector: budget_vec(u64::from(max_hops), 4, work_total, bytes_total),
            deadline: expires_at,
        });
        let child_work = work_total / 2;
        let child_bytes = bytes_total / 2;
        let child_grant = alloc
            .allocate(
                "relay-2",
                budget_vec(u64::from(max_hops - 1), 2, child_work, child_bytes),
                now,
            )
            .map_err(|e| TestCaseError::fail(format!("allocate failed: {e:?}")))?;
        prop_assert_eq!(child_grant.vector.get(&Dimension::Hops).copied(), Some(u64::from(max_hops - 1)));
        let rem = alloc.remaining();
        prop_assert_eq!(rem.get(&Dimension::Work).copied(), Some(work_total - child_work));
        prop_assert_eq!(rem.get(&Dimension::Bytes).copied(), Some(bytes_total - child_bytes));

        let spent_delta = budget_vec(1, 1, child_work, child_bytes);
        ledger
            .record_use(&res_id, &spent_delta, now)
            .map_err(|e| TestCaseError::fail(format!("record_use failed: {e:?}")))?;
        // Production ScopedLedger::close returns the REFUND (unused held
        // amounts), not the spent total (b16 close:283).
        let refund = ledger
            .close(&res_id)
            .map_err(|e| TestCaseError::fail(format!("close failed: {e:?}")))?;
        prop_assert_eq!(refund.get(&Dimension::Work).copied(), Some(work_total - child_work));
        prop_assert_eq!(ledger.held(&q_scope, Dimension::Work), 0);
        prop_assert_eq!(ledger.spent(&q_scope, Dimension::Work), child_work);
    }

    /// `plan_exchange` enforces `SyncScopeConfig` capacity caps, excludes wrong-scope /
    /// wrong-tenant / unauthorized / expired records, and converges on identical live sets.
    #[test]
    fn sync_scope_exchange_plan_respects_capacity_and_policy_boundaries(
        scope_id in "[a-z]{3,8}",
        tenant_id in "[a-z]{3,8}",
        cap in 1usize..6usize,
        n_extra in 1usize..6usize,
        now in 1_000u64..10_000u64,
    ) {
        let cfg = SyncScopeConfig::new(scope_id.clone(), tenant_id.clone())
            .with_capacity(cap)
            .with_retention(500);
        let policy = peer_policy("peer-a", &scope_id, PeerClass::FullyTrusted);
        let gate = GateEvidence::all_pass();

        let total_valid = cap + n_extra;
        let mut local = Vec::new();
        for i in 0..total_valid {
            local.push(ScopedRecord::live(
                format!("rec-{i:02}"),
                scope_id.clone(),
                tenant_id.clone(),
                format!("dig-{i:02}"),
                now - 10,
            ));
        }
        // Add one outside-scope, one wrong-tenant, one unauthorized, and one expired record.
        local.push(ScopedRecord::live(
            "x-outside",
            format!("{scope_id}-other"),
            tenant_id.clone(),
            "dig-out",
            now - 10,
        ));
        local.push(ScopedRecord::live(
            "x-tenant",
            scope_id.clone(),
            format!("{tenant_id}-other"),
            "dig-ten",
            now - 10,
        ));
        let mut unauth = ScopedRecord::live(
            "x-unauth",
            scope_id.clone(),
            tenant_id.clone(),
            "dig-unauth",
            now - 10,
        );
        unauth.authorized = false;
        local.push(unauth);
        local.push(ScopedRecord::live(
            "x-expired",
            scope_id.clone(),
            tenant_id.clone(),
            "dig-exp",
            now - 600,
        ));

        let plan = plan_exchange(&cfg, &local, &[], Some(&policy), &gate, now);
        prop_assert_eq!(plan.push_content.len(), cap);
        for excluded_id in ["x-outside", "x-tenant", "x-unauth", "x-expired"] {
            prop_assert!(!plan.push_content.iter().any(|id| id == excluded_id));
        }
        let held_count = plan
            .divergence
            .iter()
            .filter(|d| d.kind == DivergenceKind::HeldAtCapacity)
            .count();
        prop_assert_eq!(held_count, n_extra);

        // Identical in-scope live sets converge cleanly with no pending transfer.
        let identical: Vec<ScopedRecord> = (0..cap)
            .map(|i| {
                ScopedRecord::live(
                    format!("eq-{i:02}"),
                    scope_id.clone(),
                    tenant_id.clone(),
                    format!("dig-eq-{i:02}"),
                    now - 10,
                )
            })
            .collect();
        let eq_plan = plan_exchange(&cfg, &identical, &identical, Some(&policy), &gate, now);
        prop_assert!(!eq_plan.has_pending_transfer());
        prop_assert!(eq_plan.converged());
    }

    /// `verify_response` accepts valid relayed responses with receipts, rejects tampered
    /// scopes, and aligns expiry refusal with `ScopedLedger` at `now == expires_at`.
    #[test]
    fn relayed_response_provenance_and_budget_expiry_boundary(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        responder_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        scope_bytes in proptest::collection::vec(any::<u8>(), 1..24),
        issued_at in 50u64..5_000u64,
        ttl in 10u64..2_000u64,
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let relay_sk = SigningKey::from_bytes(&relay_seed);
        let responder_sk = SigningKey::from_bytes(&responder_seed);

        let relay_pk = relay_sk.verifying_key().to_bytes();
        let responder_pk = responder_sk.verifying_key().to_bytes();
        prop_assume!(relay_pk != responder_pk);

        let expires_at = issued_at + ttl;
        let now = issued_at + 1;

        let binding = QueryBinding {
            query_digest,
            scope: scope_bytes.clone(),
            issued_at,
            expires_at,
            initial_max_hops: 3,
        };
        let query = OriginQuery::sign(&origin_sk, nonce, binding);
        let grant = RelayGrant::issue(&relay_sk, &query, None, responder_pk, expires_at);

        let mut response = SignedResponse {
            request_id: query.request_id,
            responder_id: responder_pk,
            scope: scope_bytes.clone(),
            policy_digest,
            completeness: Completeness::Complete,
            results: vec![b"ok".to_vec()],
            generated_at: now,
            signature: [0u8; 64],
        };
        response.sign(&responder_sk);

        let receipt = ForwardingReceipt::issue(&relay_sk, &grant, &response, now);
        let relayed = RelayedResponse {
            response: response.clone(),
            grants: vec![grant.clone()],
            receipts: vec![receipt.clone()],
        };

        let verified = verify_response(&query, &relay_pk, &relayed, now)
            .map_err(|e| TestCaseError::fail(format!("verify_response failed: {e:?}")))?;
        prop_assert_eq!(verified.responder, responder_pk);
        prop_assert_eq!(verified.relays, vec![relay_pk]);

        // Tampering scope fails verify_response with ScopeMismatch.
        let mut bad_scope = response;
        bad_scope.scope.push(0xFF);
        bad_scope.sign(&responder_sk);
        let bad_receipt = ForwardingReceipt::issue(&relay_sk, &grant, &bad_scope, now);
        let tampered = RelayedResponse {
            response: bad_scope,
            grants: vec![grant],
            receipts: vec![bad_receipt],
        };
        prop_assert_eq!(
            verify_response(&query, &relay_pk, &tampered, now),
            Err(ResponseError::ScopeMismatch)
        );

        // At now == expires_at, both verify_response and ScopedLedger refuse with Expired.
        prop_assert_eq!(
            verify_response(&query, &relay_pk, &relayed, expires_at),
            Err(ResponseError::Chain(ChainError::Query(QueryError::Expired)))
        );
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), 100);
        let mut ledger = ScopedLedger::new(limits, 10);
        let mut w = Vector::new();
        w.insert(Dimension::Work, 10);
        prop_assert_eq!(
            ledger.reserve(query.request_id.0, w, vec![Scope::Node], expires_at, expires_at),
            Err(BudgetError::Expired)
        );
    }
}
