//! Cross-module property-based tests for `id-sync` federation slice
//! `b17_query_grants` (Run 57, `Refs #4406`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, OriginQuery, QueryError, RelayGrant,
    RelayedResponse, ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use proptest::prelude::*;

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
    #[test]
    fn origin_query_sign_verify_and_boundary_errors(
        seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        qdigest in any::<[u8; 32]>(),
        scope in proptest::collection::vec(any::<u8>(), 0..64),
        issued_at in 1_000_u64..1_000_000,
        ttl in 10_u64..100_000,
        hops in 1_u32..=HOP_CEILING,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let binding = make_binding(qdigest, scope, issued_at, ttl, hops);
        let query = OriginQuery::sign(&key, nonce, binding.clone());

        // Valid before expiry.
        prop_assert_eq!(query.verify(issued_at), Ok(()));
        prop_assert_eq!(query.verify(binding.expires_at - 1), Ok(()));

        // Expired at and after expires_at.
        prop_assert_eq!(query.verify(binding.expires_at), Err(QueryError::Expired));
        prop_assert_eq!(
            query.verify(binding.expires_at.saturating_add(1)),
            Err(QueryError::Expired)
        );

        // RequestId mismatch is caught before signature.
        let mut bad_id = query.clone();
        bad_id.request_id.0[0] ^= 0xFF;
        prop_assert_eq!(bad_id.verify(issued_at), Err(QueryError::RequestIdMismatch));

        // Corrupted signature fails verification.
        let mut bad_sig = query;
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(bad_sig.verify(issued_at), Err(QueryError::BadSignature));
    }

    #[test]
    fn origin_query_rejects_out_of_range_hop_bounds(
        seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        qdigest in any::<[u8; 32]>(),
        excess in 1_u32..100,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let zero_hops = OriginQuery::sign(&key, nonce, make_binding(qdigest, b"s".to_vec(), 100, 500, 0));
        prop_assert_eq!(zero_hops.verify(100), Err(QueryError::HopBound));

        let too_many = OriginQuery::sign(
            &key,
            nonce,
            make_binding(qdigest, b"s".to_vec(), 100, 500, HOP_CEILING + excess),
        );
        prop_assert_eq!(too_many.verify(100), Err(QueryError::HopBound));
        prop_assert_eq!(QueryError::HopBound.as_str(), "hop_bound");
    }

    #[test]
    fn grant_chain_and_relayed_response_end_to_end_invariants(
        origin_seed in any::<[u8; 32]>(),
        relay1_seed in any::<[u8; 32]>(),
        relay2_seed in any::<[u8; 32]>(),
        responder_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        qdigest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        scope in proptest::collection::vec(any::<u8>(), 1..32),
        results in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..32), 0..4),
        issued_at in 10_000_u64..100_000,
        ttl in 100_u64..10_000,
        narrow1 in 0_u64..30,
        narrow2 in 0_u64..30,
        comp_idx in 0_u8..3,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay1_key = SigningKey::from_bytes(&relay1_seed);
        let relay2_key = SigningKey::from_bytes(&relay2_seed);
        let responder_key = SigningKey::from_bytes(&responder_seed);

        let r1_pub = relay1_key.verifying_key().to_bytes();
        let r2_pub = relay2_key.verifying_key().to_bytes();
        let resp_pub = responder_key.verifying_key().to_bytes();

        let binding = make_binding(qdigest, scope.clone(), issued_at, ttl, 4);
        let query = OriginQuery::sign(&origin_key, nonce, binding.clone());

        let exp1 = binding.expires_at.saturating_sub(narrow1).max(issued_at + 10);
        let exp2 = exp1.saturating_sub(narrow2).max(issued_at + 5);

        let g1 = RelayGrant::issue(&relay1_key, &query, None, r2_pub, exp1);
        let g2 = RelayGrant::issue(&relay2_key, &query, Some(&g1), resp_pub, exp2);
        let grants = vec![g1.clone(), g2.clone()];

        let path = verify_chain(&query, &grants, issued_at + 1).unwrap();
        prop_assert_eq!(path.depth(), 2);
        prop_assert_eq!(path.relays.clone(), vec![r1_pub, r2_pub]);
        prop_assert_eq!(path.holder, Some(resp_pub));
        prop_assert_eq!(path.remaining_hops, 1);
        prop_assert!(path.can_forward());
        prop_assert!(path.visits(&r1_pub));
        prop_assert!(path.visits(&r2_pub));

        // Expiry widening at hop 1 is refused.
        let widened = RelayGrant::issue(&relay2_key, &query, Some(&g1), resp_pub, exp1 + 1);
        prop_assert_eq!(
            verify_chain(&query, &[g1.clone(), widened], issued_at + 1),
            Err(ChainError::ExpiryWidened { index: 1 })
        );

        let completeness = match comp_idx {
            0 => Completeness::Unstated,
            1 => Completeness::Partial,
            _ => Completeness::Complete,
        };
        prop_assert_eq!(completeness.is_complete(), comp_idx == 2);
        prop_assert!(!completeness.as_str().is_empty());

        let mut response = SignedResponse {
            request_id: query.request_id,
            responder_id: resp_pub,
            scope: scope.clone(),
            policy_digest,
            completeness,
            results,
            generated_at: issued_at + 2,
            signature: [0; 64],
        };
        response.sign(&responder_key);

        let rec1 = ForwardingReceipt::issue(&relay1_key, &g1, &response, issued_at + 3);
        let rec2 = ForwardingReceipt::issue(&relay2_key, &g2, &response, issued_at + 3);

        let relayed = RelayedResponse {
            response: response.clone(),
            grants: grants.clone(),
            receipts: vec![rec1, rec2],
        };
        let verified = verify_response(&query, &r1_pub, &relayed, issued_at + 4).unwrap();
        prop_assert_eq!(verified.responder, resp_pub);
        prop_assert_eq!(verified.hop_count(), 2);
        prop_assert!(!verified.is_direct());
        prop_assert_eq!(verified.response_digest, response.digest());

        // Missing a receipt triggers ReceiptCount.
        let missing_receipt = RelayedResponse {
            response: response.clone(),
            grants,
            receipts: vec![],
        };
        prop_assert_eq!(
            verify_response(&query, &r1_pub, &missing_receipt, issued_at + 4),
            Err(ResponseError::ReceiptCount)
        );

        // Scope mismatch is refused.
        let mut wrong_scope_resp = response;
        wrong_scope_resp.scope.push(0xAA);
        wrong_scope_resp.sign(&responder_key);
        let direct_wrong_scope = RelayedResponse {
            response: wrong_scope_resp,
            grants: vec![],
            receipts: vec![],
        };
        prop_assert_eq!(
            verify_response(&query, &resp_pub, &direct_wrong_scope, issued_at + 4),
            Err(ResponseError::ScopeMismatch)
        );
    }
}
