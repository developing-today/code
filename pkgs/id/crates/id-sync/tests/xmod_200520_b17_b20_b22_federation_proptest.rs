//! Additive cross-module property tests for federation slices
//! `b17_query_grants`, `b20_request_identity`, and `b22_loop_inform`
//! (Run 20261224-200520, Refs #4406, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, OriginQuery, QueryError, RelayGrant,
    RelayedResponse, ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_binding(
    query_digest: [u8; 32],
    scope: Vec<u8>,
    issued_at: u64,
    ttl: u64,
    initial_max_hops: u32,
) -> QueryBinding {
    QueryBinding {
        query_digest,
        scope,
        issued_at,
        expires_at: issued_at.saturating_add(ttl),
        initial_max_hops,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_origin_query_and_request_identity_agree(
        origin_seed in 1u8..=200u8,
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 0..32),
        issued_at in 1_000u64..100_000u64,
        ttl in 10u64..5_000u64,
        hops in 0u32..=(HOP_CEILING + 4),
    ) {
        let origin_key = signing_key(origin_seed);
        let binding = make_binding(query_digest, scope, issued_at, ttl, hops);
        let query = OriginQuery::sign(&origin_key, nonce, binding.clone());
        let identity = RequestIdentity::new(query.origin, query.nonce, binding.clone());

        prop_assert_eq!(query.request_id, identity.id);
        prop_assert_eq!(query.request_id, RequestId::derive(&query.origin, &nonce, &binding));
        prop_assert!(identity.binding_is_valid());

        let now_live = issued_at;
        let now_expired = query.binding.expires_at;
        if hops == 0 || hops > HOP_CEILING {
            prop_assert_eq!(query.verify(now_live), Err(QueryError::HopBound));
        } else {
            prop_assert_eq!(query.verify(now_live), Ok(()));
            prop_assert_eq!(query.verify(now_expired), Err(QueryError::Expired));
        }

        // Tampering with request_id breaks both OriginQuery::verify and RequestIdentity::binding_is_valid
        let mut tampered_id = identity.clone();
        tampered_id.id.0[0] ^= 0xff;
        prop_assert!(!tampered_id.binding_is_valid());

        let mut tampered_query = query.clone();
        tampered_query.request_id.0[0] ^= 0xff;
        prop_assert_eq!(tampered_query.verify(now_live), Err(QueryError::RequestIdMismatch));
    }

    #[test]
    fn prop_relay_grant_chain_and_response_receipts_verify(
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..24),
        issued_at in 1_000u64..50_000u64,
        ttl in 200u64..4_000u64,
        relay_count in 1usize..=3usize,
        policy_digest in any::<[u8; 32]>(),
    ) {
        let origin_key = signing_key(1);
        let relay_keys: Vec<SigningKey> = (0..relay_count)
            .map(|i| signing_key(10u8.saturating_add(i as u8)))
            .collect();
        let responder_key = signing_key(99);
        let responder_peer = responder_key.verifying_key().to_bytes();

        let binding = make_binding(query_digest, scope.clone(), issued_at, ttl, HOP_CEILING);
        let query = OriginQuery::sign(&origin_key, nonce, binding);
        let now = issued_at.saturating_add(5);
        let grant_exp = query.binding.expires_at;

        let mut grants = Vec::with_capacity(relay_count);
        for i in 0..relay_count {
            let child = if i + 1 < relay_count {
                relay_keys[i + 1].verifying_key().to_bytes()
            } else {
                responder_peer
            };
            let parent = grants.last();
            let g = RelayGrant::issue(&relay_keys[i], &query, parent, child, grant_exp);
            grants.push(g);
        }

        let path = verify_chain(&query, &grants, now).expect("valid relay chain");
        prop_assert_eq!(path.depth(), relay_count);
        prop_assert_eq!(path.holder, Some(responder_peer));
        // verify_chain reserves one hop: remaining = ceiling - (depth + 1).
        prop_assert_eq!(path.remaining_hops, HOP_CEILING - (relay_count as u32) - 1);
        prop_assert!(path.can_forward());

        let mut response = SignedResponse {
            request_id: query.request_id,
            responder_id: responder_peer,
            scope: scope.clone(),
            policy_digest,
            completeness: Completeness::Complete,
            results: vec![b"row-1".to_vec()],
            generated_at: now,
            signature: [0u8; 64],
        };
        response.sign(&responder_key);

        let receipts: Vec<ForwardingReceipt> = relay_keys
            .iter()
            .zip(grants.iter())
            .map(|(k, g)| ForwardingReceipt::issue(k, g, &response, now))
            .collect();

        let asked = relay_keys[0].verifying_key().to_bytes();
        let relayed = RelayedResponse {
            response: response.clone(),
            grants: grants.clone(),
            receipts: receipts.clone(),
        };

        let verified = verify_response(&query, &asked, &relayed, now).expect("valid relayed response");
        prop_assert_eq!(verified.responder, responder_peer);
        prop_assert_eq!(verified.hop_count(), relay_count);
        prop_assert!(!verified.is_direct());

        // Missing receipt triggers ReceiptCount
        let mut short_receipts = relayed.clone();
        short_receipts.receipts.pop();
        prop_assert_eq!(
            verify_response(&query, &asked, &short_receipts, now),
            Err(ResponseError::ReceiptCount)
        );

        // Tampered scope re-signed by responder triggers ScopeMismatch
        let mut wrong_scope = response;
        wrong_scope.scope.push(0x42);
        wrong_scope.sign(&responder_key);
        let wrong_scope_receipts: Vec<ForwardingReceipt> = relay_keys
            .iter()
            .zip(grants.iter())
            .map(|(k, g)| ForwardingReceipt::issue(k, g, &wrong_scope, now))
            .collect();
        let bad_scope_relayed = RelayedResponse {
            response: wrong_scope,
            grants,
            receipts: wrong_scope_receipts,
        };
        prop_assert_eq!(
            verify_response(&query, &asked, &bad_scope_relayed, now),
            Err(ResponseError::ScopeMismatch)
        );
    }

    #[test]
    fn prop_loop_informer_dedup_and_loop_evidence_roundtrip(
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 0..24),
        issued_at in 1_000u64..50_000u64,
        ttl in 100u64..3_000u64,
        inform_dups in any::<bool>(),
    ) {
        let origin_key = signing_key(2);
        let peer_a_key = signing_key(3);
        let peer_b_key = signing_key(4);
        let peer_a = peer_a_key.verifying_key().to_bytes();
        let peer_b = peer_b_key.verifying_key().to_bytes();

        let binding = make_binding(query_digest, scope, issued_at, ttl, HOP_CEILING);
        let query = OriginQuery::sign(&origin_key, nonce, binding);
        let now = issued_at.saturating_add(1);

        let mut informer = LoopInformer::new(peer_a_key.clone(), 16, 60);
        informer.set_inform_duplicates(inform_dups);

        // First direct arrival runs
        let first = informer.arrive(&query, &[], true, now);
        prop_assert_eq!(first, Arrival::Run);

        // Unaddressed direct arrival is refused
        prop_assert_eq!(
            informer.arrive(&query, &[], false, now),
            Arrival::Refused(Refusal::NotAddressed)
        );

        // Second arrival while in-flight is a duplicate
        let dup_in_flight = informer.arrive(&query, &[], true, now);
        match dup_in_flight {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(completed, None);
                if inform_dups {
                    let n = notice.expect("duplicate notice expected");
                    prop_assert_eq!(n.kind, NoticeKind::DuplicateInFlight);
                    prop_assert_eq!(verify_notice(&query, &n), Ok(()));
                } else {
                    prop_assert!(notice.is_none());
                }
            }
            other => prop_assert!(false, "expected Arrival::Duplicate, got {other:?}"),
        }

        // Complete request and check cached duplicate outcome
        prop_assert_eq!(informer.complete(&query, outcome), Ok(()));
        let dup_done = informer.arrive(&query, &[], true, now);
        match dup_done {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(completed, Some(outcome));
                if inform_dups {
                    let n = notice.expect("completed duplicate notice expected");
                    prop_assert_eq!(n.kind, NoticeKind::DuplicateCompleted { outcome });
                    prop_assert_eq!(verify_notice(&query, &n), Ok(()));
                } else {
                    prop_assert!(notice.is_none());
                }
            }
            other => prop_assert!(false, "expected Arrival::Duplicate, got {other:?}"),
        }

        // Cyclic grant chain peer_a -> peer_b -> peer_a yields verifiable Loop notice
        let g1 = RelayGrant::issue(&peer_a_key, &query, None, peer_b, query.binding.expires_at);
        let g2 = RelayGrant::issue(&peer_b_key, &query, Some(&g1), peer_a, query.binding.expires_at);
        let loop_arrival = informer.arrive(&query, &[g1, g2], true, now);
        match loop_arrival {
            Arrival::Loop { notice } => {
                prop_assert!(notice.kind.is_loop());
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));
                let recipients = notice.recipients();
                prop_assert!(recipients.contains(&query.origin));
                prop_assert!(recipients.contains(&peer_b));
            }
            other => prop_assert!(false, "expected Arrival::Loop, got {other:?}"),
        }
    }

    #[test]
    fn prop_dedup_ledger_replay_capacity_and_prune(
        origin in any::<[u8; 32]>(),
        nonce1 in any::<[u8; 32]>(),
        nonce2 in any::<[u8; 32]>(),
        digest1 in any::<[u8; 32]>(),
        digest2 in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        issued_at in 1_000u64..20_000u64,
        ttl in 10u64..500u64,
        grace in 5u64..200u64,
    ) {
        prop_assume!(nonce1 != nonce2);
        prop_assume!(digest1 != digest2);

        let b1 = make_binding(digest1, b"s1".to_vec(), issued_at, ttl, 4);
        let b2 = make_binding(digest2, b"s2".to_vec(), issued_at, ttl, 4);
        let id1 = RequestIdentity::new(origin, nonce1, b1);
        let replay_same_nonce = RequestIdentity::new(origin, nonce1, b2.clone());
        let id2 = RequestIdentity::new(origin, nonce2, b2);

        let mut ledger = DedupLedger::new(1, grace);
        prop_assert_eq!(ledger.observe(&id1, issued_at), Classification::New);
        prop_assert_eq!(ledger.observe(&replay_same_nonce, issued_at), Classification::Replay);
        prop_assert_eq!(ledger.observe(&id2, issued_at), Classification::LedgerFull);

        // Complete id1 with outcome; conflicting outcome must fail
        prop_assert_eq!(ledger.complete(&id1, outcome), Ok(()));
        let mut alt_outcome = outcome;
        alt_outcome[0] ^= 1;
        prop_assert_eq!(ledger.complete(&id1, alt_outcome), Err(DedupError::OutcomeConflict));
        prop_assert_eq!(ledger.cached_outcome(&id1.id), Some(outcome));

        // Past expiry but within grace: Expired, not yet prunable
        let exp = id1.binding.expires_at;
        prop_assert_eq!(ledger.observe(&id1, exp), Classification::Expired);
        prop_assert_eq!(ledger.prune(exp), 0);

        // Past expiry + grace: prunable and frees slot for id2
        let after_grace = exp.saturating_add(grace).saturating_add(1);
        prop_assert_eq!(ledger.prune(after_grace), 1);
        prop_assert!(ledger.is_empty());

        // Chain error sanity check on empty hop bound
        let bad_key = signing_key(7);
        let bad_binding = make_binding(digest1, vec![], issued_at, ttl, 0);
        let bad_query = OriginQuery::sign(&bad_key, nonce1, bad_binding);
        prop_assert_eq!(verify_chain(&bad_query, &[], issued_at), Err(ChainError::Query(QueryError::HopBound)));
    }
}
