//! Property-based and boundary tests for `federation::slices::b17_query_grants`.
//!
//! Verifies `OriginQuery` signing and validation, `RelayGrant` chain depth and
//! expiry narrowing invariants, direct vs. relayed `SignedResponse` and
//! `ForwardingReceipt` verification, tampering rejection, and error labels.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, OriginQuery, QueryError, RelayGrant,
    RelayedResponse, ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::{QueryBinding, RequestId};
use proptest::prelude::*;

fn make_binding(
    query_digest: [u8; 32],
    scope: Vec<u8>,
    issued_at: u64,
    expires_at: u64,
    initial_max_hops: u32,
) -> QueryBinding {
    QueryBinding {
        query_digest,
        scope,
        issued_at,
        expires_at,
        initial_max_hops,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn origin_query_verification_and_error_paths(
        origin_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        issued_at in 10u64..100_000u64,
        ttl in 10u64..10_000u64,
        max_hops in 1u32..=HOP_CEILING,
    ) {
        let sk = SigningKey::from_bytes(&origin_seed);
        let expires_at = issued_at.saturating_add(ttl);
        let binding = make_binding(query_digest, b"sync:read".to_vec(), issued_at, expires_at, max_hops);
        let query = OriginQuery::sign(&sk, nonce, binding);

        prop_assert_eq!(query.verify(issued_at), Ok(()));
        prop_assert_eq!(query.verify(expires_at), Err(QueryError::Expired));

        let mut bad_id = query.clone();
        bad_id.request_id = RequestId([0xAAu8; 32]);
        if bad_id.request_id != query.request_id {
            prop_assert_eq!(bad_id.verify(issued_at), Err(QueryError::RequestIdMismatch));
        }

        let mut bad_sig = query.clone();
        bad_sig.signature[0] ^= 0xFF;
        prop_assert_eq!(bad_sig.verify(issued_at), Err(QueryError::BadSignature));

        let zero_hops = OriginQuery::sign(
            &sk,
            nonce,
            make_binding(query_digest, b"sync:read".to_vec(), issued_at, expires_at, 0),
        );
        prop_assert_eq!(zero_hops.verify(issued_at), Err(QueryError::HopBound));

        let over_hops = OriginQuery::sign(
            &sk,
            nonce,
            make_binding(query_digest, b"sync:read".to_vec(), issued_at, expires_at, HOP_CEILING + 1),
        );
        prop_assert_eq!(over_hops.verify(issued_at), Err(QueryError::HopBound));
    }

    #[test]
    fn relay_grant_chain_and_response_end_to_end_verification(
        origin_seed in any::<[u8; 32]>(),
        r1_seed in any::<[u8; 32]>(),
        r2_seed in any::<[u8; 32]>(),
        resp_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        issued_at in 100u64..100_000u64,
        max_hops in 3u32..=HOP_CEILING,
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let r1_sk = SigningKey::from_bytes(&r1_seed);
        let r2_sk = SigningKey::from_bytes(&r2_seed);
        let resp_sk = SigningKey::from_bytes(&resp_seed);

        let r1_pk = r1_sk.verifying_key().to_bytes();
        let r2_pk = r2_sk.verifying_key().to_bytes();
        let resp_pk = resp_sk.verifying_key().to_bytes();
        let expires_at = issued_at.saturating_add(500);

        let binding = make_binding(query_digest, b"sync:query".to_vec(), issued_at, expires_at, max_hops);
        let query = OriginQuery::sign(&origin_sk, nonce, binding);

        // Direct response verification (no grants, no receipts).
        let mut direct_resp = SignedResponse {
            request_id: query.request_id,
            responder_id: resp_pk,
            scope: b"sync:query".to_vec(),
            policy_digest,
            completeness: Completeness::Complete,
            results: vec![b"item-1".to_vec()],
            generated_at: issued_at,
            signature: [0u8; 64],
        };
        direct_resp.sign(&resp_sk);

        let direct_verified = verify_response(
            &query,
            &resp_pk,
            &RelayedResponse {
                response: direct_resp.clone(),
                grants: vec![],
                receipts: vec![],
            },
            issued_at,
        );
        prop_assert!(direct_verified.is_ok());
        if let Ok(v) = direct_verified {
            prop_assert!(v.is_direct());
            prop_assert_eq!(v.hop_count(), 0);
            prop_assert_eq!(v.responder, resp_pk);
            prop_assert_eq!(v.response_digest, direct_resp.digest());
        }

        // 2-hop relayed response verification.
        let g1 = RelayGrant::issue(&r1_sk, &query, None, r2_pk, expires_at.saturating_sub(10));
        let g2 = RelayGrant::issue(&r2_sk, &query, Some(&g1), resp_pk, expires_at.saturating_sub(20));

        let path = verify_chain(&query, &[g1.clone(), g2.clone()], issued_at);
        prop_assert!(path.is_ok());
        if let Ok(p) = path {
            prop_assert_eq!(p.depth(), 2);
            prop_assert!(p.visits(&r1_pk));
            prop_assert!(p.visits(&r2_pk));
            prop_assert_eq!(p.holder, Some(resp_pk));
            prop_assert_eq!(p.remaining_hops, max_hops.saturating_sub(3));
            prop_assert_eq!(p.can_forward(), max_hops > 3);
        }

        let rec1 = ForwardingReceipt::issue(&r1_sk, &g1, &direct_resp, issued_at);
        let rec2 = ForwardingReceipt::issue(&r2_sk, &g2, &direct_resp, issued_at);

        let relayed_verified = verify_response(
            &query,
            &r1_pk,
            &RelayedResponse {
                response: direct_resp,
                grants: vec![g1, g2],
                receipts: vec![rec1, rec2],
            },
            issued_at,
        );
        prop_assert!(relayed_verified.is_ok());
        if let Ok(v) = relayed_verified {
            prop_assert!(!v.is_direct());
            prop_assert_eq!(v.hop_count(), 2);
            prop_assert_eq!(v.relays, vec![r1_pk, r2_pk]);
        }
    }

    #[test]
    fn chain_and_response_tampering_rejected(
        origin_seed in any::<[u8; 32]>(),
        r1_seed in any::<[u8; 32]>(),
        resp_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        issued_at in 100u64..50_000u64,
    ) {
        prop_assume!(r1_seed != other_seed && resp_seed != other_seed);
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let r1_sk = SigningKey::from_bytes(&r1_seed);
        let resp_sk = SigningKey::from_bytes(&resp_seed);
        let other_sk = SigningKey::from_bytes(&other_seed);

        let r1_pk = r1_sk.verifying_key().to_bytes();
        let resp_pk = resp_sk.verifying_key().to_bytes();
        let other_pk = other_sk.verifying_key().to_bytes();
        let expires_at = issued_at.saturating_add(500);

        let query = OriginQuery::sign(
            &origin_sk,
            nonce,
            make_binding(query_digest, b"scope:a".to_vec(), issued_at, expires_at, 2),
        );

        let widened = RelayGrant::issue(&r1_sk, &query, None, resp_pk, expires_at.saturating_add(1));
        prop_assert_eq!(
            verify_chain(&query, &[widened], issued_at),
            Err(ChainError::ExpiryWidened { index: 0 })
        );

        let g1 = RelayGrant::issue(&r1_sk, &query, None, resp_pk, expires_at);
        let g2_over = RelayGrant::issue(&resp_sk, &query, Some(&g1), other_pk, expires_at);
        prop_assert_eq!(
            verify_chain(&query, &[g1.clone(), g2_over], issued_at),
            Err(ChainError::HopBoundExceeded { index: 1 })
        );

        let mut bad_g1 = g1.clone();
        bad_g1.signature[0] ^= 0xFF;
        prop_assert_eq!(
            verify_chain(&query, &[bad_g1], issued_at),
            Err(ChainError::BadSignature { index: 0 })
        );

        let mut resp = SignedResponse {
            request_id: query.request_id,
            responder_id: resp_pk,
            scope: b"scope:a".to_vec(),
            policy_digest: [1u8; 32],
            completeness: Completeness::Partial,
            results: vec![],
            generated_at: issued_at,
            signature: [0u8; 64],
        };
        resp.sign(&resp_sk);
        let rec1 = ForwardingReceipt::issue(&r1_sk, &g1, &resp, issued_at);

        prop_assert_eq!(
            verify_response(
                &query,
                &other_pk,
                &RelayedResponse {
                    response: resp.clone(),
                    grants: vec![g1.clone()],
                    receipts: vec![rec1.clone()],
                },
                issued_at,
            ),
            Err(ResponseError::NotTheAskedPeer)
        );

        prop_assert_eq!(
            verify_response(
                &query,
                &r1_pk,
                &RelayedResponse {
                    response: resp.clone(),
                    grants: vec![g1.clone()],
                    receipts: vec![],
                },
                issued_at,
            ),
            Err(ResponseError::ReceiptCount)
        );

        let mut bad_rec = rec1;
        bad_rec.signature[0] ^= 0xFF;
        prop_assert_eq!(
            verify_response(
                &query,
                &r1_pk,
                &RelayedResponse {
                    response: resp.clone(),
                    grants: vec![g1.clone()],
                    receipts: vec![bad_rec],
                },
                issued_at,
            ),
            Err(ResponseError::BadReceiptSignature { index: 0 })
        );

        let mut wrong_scope = resp;
        wrong_scope.scope = b"scope:b".to_vec();
        wrong_scope.sign(&resp_sk);
        let rec_scope = ForwardingReceipt::issue(&r1_sk, &g1, &wrong_scope, issued_at);
        prop_assert_eq!(
            verify_response(
                &query,
                &r1_pk,
                &RelayedResponse {
                    response: wrong_scope,
                    grants: vec![g1],
                    receipts: vec![rec_scope],
                },
                issued_at,
            ),
            Err(ResponseError::ScopeMismatch)
        );
    }
}

#[test]
fn error_and_completeness_labels_are_non_empty() {
    for err in [
        QueryError::RequestIdMismatch,
        QueryError::BadSignature,
        QueryError::HopBound,
        QueryError::Expired,
    ] {
        assert!(!err.as_str().is_empty());
    }

    assert_eq!(ChainError::Query(QueryError::Expired).grant_index(), None);
    assert_eq!(ChainError::BrokenLink { index: 2 }.grant_index(), Some(2));
    assert!(!ChainError::BrokenLink { index: 0 }.as_str().is_empty());

    for err in [
        ResponseError::NotTheAskedPeer,
        ResponseError::ResponderMismatch,
        ResponseError::WrongRequest,
        ResponseError::ScopeMismatch,
        ResponseError::BadResponderSignature,
        ResponseError::ReceiptCount,
        ResponseError::ReceiptMismatch { index: 0 },
        ResponseError::BadReceiptSignature { index: 0 },
    ] {
        assert!(!err.as_str().is_empty());
    }

    assert!(!Completeness::Unstated.is_complete());
    assert!(!Completeness::Partial.is_complete());
    assert!(Completeness::Complete.is_complete());
    assert!(!Completeness::Complete.as_str().is_empty());
}
