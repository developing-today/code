//! Property-based invariants for `federation::slices::b17_query_grants`.
//!
//! Covers `OriginQuery` signing and verification bounds, multi-hop `RelayGrant`
//! chains (`verify_chain`), `SignedResponse` and `ForwardingReceipt` end-to-end
//! verification (`verify_response`), tamper detection across `QueryError`,
//! `ChainError`, and `ResponseError`, and direct-response boundaries.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, ORIGIN_QUERY_DOMAIN, OriginQuery,
    QueryError, RECEIPT_DOMAIN, RELAY_GRANT_DOMAIN, RESPONSE_DOMAIN, RelayGrant, RelayedResponse,
    ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use proptest::prelude::*;

fn make_binding(
    query_digest: [u8; 32],
    scope: Vec<u8>,
    issued_at: u64,
    ttl: u64,
    max_hops: u32,
) -> QueryBinding {
    QueryBinding {
        query_digest,
        scope,
        issued_at,
        expires_at: issued_at.saturating_add(ttl),
        initial_max_hops: max_hops,
    }
}

proptest! {
    #[test]
    fn origin_query_verify_and_error_bounds(
        origin_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..24),
        issued_at in 10u64..5_000,
        ttl in 10u64..1_000,
        max_hops in 1u32..=HOP_CEILING,
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let binding = make_binding(query_digest, scope, issued_at, ttl, max_hops);
        let query = OriginQuery::sign(&origin_sk, nonce, binding.clone());

        prop_assert_eq!(query.verify(issued_at), Ok(()));
        prop_assert_eq!(query.verify(binding.expires_at), Err(QueryError::Expired));

        let mut bad_sig = query.clone();
        bad_sig.signature[0] ^= 0xFF;
        prop_assert_eq!(bad_sig.verify(issued_at), Err(QueryError::BadSignature));

        let mut bad_id = query;
        bad_id.request_id.0[0] ^= 0x01;
        prop_assert_eq!(bad_id.verify(issued_at), Err(QueryError::RequestIdMismatch));

        let zero_hops = OriginQuery::sign(&origin_sk, nonce, make_binding(query_digest, vec![1], issued_at, ttl, 0));
        prop_assert_eq!(zero_hops.verify(issued_at), Err(QueryError::HopBound));

        let over_hops = OriginQuery::sign(
            &origin_sk,
            nonce,
            make_binding(query_digest, vec![1], issued_at, ttl, HOP_CEILING.saturating_add(1)),
        );
        prop_assert_eq!(over_hops.verify(issued_at), Err(QueryError::HopBound));
    }

    #[test]
    fn two_hop_grant_chain_and_relayed_response_round_trip(
        origin_seed in any::<[u8; 32]>(),
        r1_seed in any::<[u8; 32]>(),
        r2_seed in any::<[u8; 32]>(),
        resp_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..24),
        policy_digest in any::<[u8; 32]>(),
        result_item in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let r1_sk = SigningKey::from_bytes(&r1_seed);
        let r2_sk = SigningKey::from_bytes(&r2_seed);
        let resp_sk = SigningKey::from_bytes(&resp_seed);

        let r1_pk = r1_sk.verifying_key().to_bytes();
        let r2_pk = r2_sk.verifying_key().to_bytes();
        let resp_pk = resp_sk.verifying_key().to_bytes();
        prop_assume!(r1_pk != r2_pk && r2_pk != resp_pk && r1_pk != resp_pk);

        let now = 1_000u64;
        let binding = make_binding(query_digest, scope.clone(), now, 500, 4);
        let query = OriginQuery::sign(&origin_sk, nonce, binding);

        let g1 = RelayGrant::issue(&r1_sk, &query, None, r2_pk, now + 400);
        let g2 = RelayGrant::issue(&r2_sk, &query, Some(&g1), resp_pk, now + 300);

        let path = verify_chain(&query, &[g1.clone(), g2.clone()], now);
        prop_assert!(path.is_ok());
        if let Ok(gp) = path {
            prop_assert_eq!(gp.depth(), 2);
            prop_assert!(gp.visits(&r1_pk));
            prop_assert!(gp.visits(&r2_pk));
            prop_assert_eq!(gp.holder, Some(resp_pk));
            prop_assert!(gp.can_forward());
        }

        let mut response = SignedResponse {
            request_id: query.request_id,
            responder_id: resp_pk,
            scope,
            policy_digest,
            completeness: Completeness::Complete,
            results: vec![result_item],
            generated_at: now + 10,
            signature: [0u8; 64],
        };
        response.sign(&resp_sk);

        let rcpt1 = ForwardingReceipt::issue(&r1_sk, &g1, &response, now + 12);
        let rcpt2 = ForwardingReceipt::issue(&r2_sk, &g2, &response, now + 11);

        let relayed = RelayedResponse {
            response: response.clone(),
            grants: vec![g1.clone(), g2.clone()],
            receipts: vec![rcpt1.clone(), rcpt2],
        };

        let verified = verify_response(&query, &r1_pk, &relayed, now + 20);
        prop_assert!(verified.is_ok());
        if let Ok(vr) = verified {
            prop_assert!(!vr.is_direct());
            prop_assert_eq!(vr.hop_count(), 2);
            prop_assert_eq!(vr.responder, resp_pk);
            prop_assert_eq!(vr.response_digest, response.digest());
        }

        // Tamper checks: wrong asked peer, missing receipt, widened expiry.
        prop_assert_eq!(
            verify_response(&query, &r2_pk, &relayed, now + 20),
            Err(ResponseError::NotTheAskedPeer)
        );
        let missing_rcpt = RelayedResponse {
            receipts: vec![rcpt1],
            ..relayed
        };
        prop_assert_eq!(
            verify_response(&query, &r1_pk, &missing_rcpt, now + 20),
            Err(ResponseError::ReceiptCount)
        );

        let mut widened = RelayGrant::issue(&r2_sk, &query, Some(&g1), resp_pk, now + 450);
        widened.sign(&r2_sk);
        prop_assert_eq!(
            verify_chain(&query, &[g1, widened], now),
            Err(ChainError::ExpiryWidened { index: 1 })
        );
    }
}

#[test]
fn direct_response_and_domain_constants_boundaries() {
    assert_eq!(HOP_CEILING, 8);
    assert!(!ORIGIN_QUERY_DOMAIN.is_empty());
    assert!(!RELAY_GRANT_DOMAIN.is_empty());
    assert!(!RESPONSE_DOMAIN.is_empty());
    assert!(!RECEIPT_DOMAIN.is_empty());
    assert!(Completeness::Complete.is_complete());
    assert!(!Completeness::Partial.is_complete());
    assert!(!Completeness::Unstated.is_complete());

    let origin_sk = SigningKey::from_bytes(&[1u8; 32]);
    let resp_sk = SigningKey::from_bytes(&[2u8; 32]);
    let resp_pk = resp_sk.verifying_key().to_bytes();

    let binding = make_binding([3u8; 32], b"world/a".to_vec(), 100, 200, 1);
    let query = OriginQuery::sign(&origin_sk, [4u8; 32], binding);

    let mut response = SignedResponse {
        request_id: query.request_id,
        responder_id: resp_pk,
        scope: b"world/a".to_vec(),
        policy_digest: [5u8; 32],
        completeness: Completeness::Partial,
        results: Vec::new(),
        generated_at: 105,
        signature: [0u8; 64],
    };
    response.sign(&resp_sk);

    let relayed = RelayedResponse {
        response: response.clone(),
        grants: Vec::new(),
        receipts: Vec::new(),
    };
    let verified = verify_response(&query, &resp_pk, &relayed, 110);
    assert!(verified.is_ok());
    if let Ok(vr) = verified {
        assert!(vr.is_direct());
        assert_eq!(vr.hop_count(), 0);
        assert_eq!(vr.responder, resp_pk);
    }

    let mut wrong_scope = response;
    wrong_scope.scope = b"world/b".to_vec();
    wrong_scope.sign(&resp_sk);
    let bad_relayed = RelayedResponse {
        response: wrong_scope,
        grants: Vec::new(),
        receipts: Vec::new(),
    };
    assert_eq!(
        verify_response(&query, &resp_pk, &bad_relayed, 110),
        Err(ResponseError::ScopeMismatch)
    );
}
