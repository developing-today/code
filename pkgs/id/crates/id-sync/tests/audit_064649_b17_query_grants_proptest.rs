#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::federation::slices::b17_query_grants`
//! (Run 74 audit, Refs #4406, Refs #20785).

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, ORIGIN_QUERY_DOMAIN, OriginQuery,
    QueryError, RECEIPT_DOMAIN, RELAY_GRANT_DOMAIN, RESPONSE_DOMAIN, RelayGrant, RelayedResponse,
    ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use proptest::prelude::*;

fn make_query(
    origin_seed: u8,
    nonce: [u8; 32],
    query_digest: [u8; 32],
    issued_at: u64,
    expires_at: u64,
    initial_max_hops: u32,
) -> OriginQuery {
    let key = SigningKey::from_bytes(&[origin_seed; 32]);
    let binding = QueryBinding {
        query_digest,
        scope: b"scope/b17".to_vec(),
        issued_at,
        expires_at,
        initial_max_hops,
    };
    OriginQuery::sign(&key, nonce, binding)
}

proptest! {
    #[test]
    fn origin_query_sign_verify_expiry_and_tamper_detection(
        origin_seed in 1u8..=200,
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        issued_at in 1_000u64..=1_000_000,
        ttl in 10u64..=3_600,
        max_hops in 1u32..=HOP_CEILING,
    ) {
        let expires_at = issued_at + ttl;
        let query = make_query(origin_seed, nonce, query_digest, issued_at, expires_at, max_hops);

        prop_assert!(query.preimage().starts_with(ORIGIN_QUERY_DOMAIN));
        prop_assert_eq!(query.verify(issued_at), Ok(()));
        prop_assert_eq!(query.verify(expires_at - 1), Ok(()));
        prop_assert_eq!(query.verify(expires_at), Err(QueryError::Expired));

        // Tampering with the signature fails verification.
        let mut bad_sig = query.clone();
        bad_sig.signature[0] ^= 0xFF;
        prop_assert_eq!(bad_sig.verify(issued_at), Err(QueryError::BadSignature));
    }

    #[test]
    fn relay_grant_chain_verifies_up_to_max_hops_and_tracks_path(
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        hops in 1usize..=4,
        issued_at in 1_000u64..=1_000_000,
        ttl in 100u64..=3_600,
    ) {
        let expires_at = issued_at + ttl;
        // Current B17 contract (`verify_chain`, b17_query_grants.rs): a
        // grant is refused with `HopBoundExceeded` when its 1-based
        // `hop_index >= initial_max_hops` — the bound is exclusive, it
        // also reserves the holder's step beyond the last relay
        // (`remaining_hops = max_hops - (depth + 1)`). A chain of `hops`
        // grants that verifies with an exhausted budget therefore needs
        // `initial_max_hops = hops + 1`.
        let max_hops = u32::try_from(hops).expect("hops fits u32") + 1;
        let query = make_query(1, nonce, query_digest, issued_at, expires_at, max_hops);

        let keys: Vec<SigningKey> = (0..=hops)
            .map(|i| SigningKey::from_bytes(&[u8::try_from(10 + i).expect("seed fits u8"); 32]))
            .collect();

        let mut grants = Vec::with_capacity(hops);
        for i in 0..hops {
            let parent = grants.last();
            let child = keys[i + 1].verifying_key().to_bytes();
            let g = RelayGrant::issue(&keys[i], &query, parent, child, expires_at);
            prop_assert!(g.preimage().starts_with(RELAY_GRANT_DOMAIN));
            grants.push(g);
        }

        let path = verify_chain(&query, &grants, issued_at + 1).expect("valid grant chain");
        prop_assert_eq!(path.depth(), hops);
        prop_assert_eq!(path.holder, Some(keys[hops].verifying_key().to_bytes()));
        prop_assert!(!path.can_forward());
        for k in &keys[..hops] {
            prop_assert!(path.visits(&k.verifying_key().to_bytes()));
        }

        // An extra hop past max_hops must be refused.
        let extra_child = SigningKey::from_bytes(&[99; 32]).verifying_key().to_bytes();
        let extra = RelayGrant::issue(&keys[hops], &query, grants.last(), extra_child, expires_at);
        grants.push(extra);
        let err = verify_chain(&query, &grants, issued_at + 1).expect_err("must exceed hop budget");
        prop_assert!(matches!(err, ChainError::HopBoundExceeded { .. }), "expected HopBoundExceeded");
    }

    #[test]
    fn relayed_response_and_forwarding_receipt_verify_end_to_end(
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..=64),
        issued_at in 1_000u64..=1_000_000,
    ) {
        let expires_at = issued_at + 600;
        let query = make_query(2, nonce, query_digest, issued_at, expires_at, 3);
        let relay_key = SigningKey::from_bytes(&[20; 32]);
        let resp_key = SigningKey::from_bytes(&[21; 32]);
        let resp_id = resp_key.verifying_key().to_bytes();

        let grant = RelayGrant::issue(&relay_key, &query, None, resp_id, expires_at);
        let mut response = SignedResponse {
            request_id: query.request_id,
            responder_id: resp_id,
            scope: query.binding.scope.clone(),
            policy_digest,
            completeness: Completeness::Complete,
            results: vec![payload],
            generated_at: issued_at + 5,
            signature: [0; 64],
        };
        response.sign(&resp_key);
        prop_assert!(response.preimage().starts_with(RESPONSE_DOMAIN));
        prop_assert!(response.completeness.is_complete());

        let receipt = ForwardingReceipt::issue(&relay_key, &grant, &response, issued_at + 6);
        prop_assert!(receipt.preimage().starts_with(RECEIPT_DOMAIN));

        let relayed = RelayedResponse {
            response: response.clone(),
            grants: vec![grant],
            receipts: vec![receipt],
        };
        let verified = verify_response(&query, &relay_key.verifying_key().to_bytes(), &relayed, issued_at + 10)
            .expect("valid relayed response");
        prop_assert!(!verified.is_direct());
        prop_assert_eq!(verified.hop_count(), 1);

        // Missing receipt must fail verification.
        let missing_receipt = RelayedResponse {
            response,
            grants: relayed.grants,
            receipts: Vec::new(),
        };
        let err = verify_response(&query, &relay_key.verifying_key().to_bytes(), &missing_receipt, issued_at + 10)
            .expect_err("receipt count mismatch must fail");
        prop_assert_eq!(err, ResponseError::ReceiptCount);
    }

    #[test]
    fn direct_response_without_grants_verifies_as_direct(
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        issued_at in 1_000u64..=1_000_000,
    ) {
        let expires_at = issued_at + 600;
        let query = make_query(3, nonce, query_digest, issued_at, expires_at, 2);
        let resp_key = SigningKey::from_bytes(&[30; 32]);

        let mut response = SignedResponse {
            request_id: query.request_id,
            responder_id: resp_key.verifying_key().to_bytes(),
            scope: query.binding.scope.clone(),
            policy_digest,
            completeness: Completeness::Partial,
            results: Vec::new(),
            generated_at: issued_at + 2,
            signature: [0; 64],
        };
        response.sign(&resp_key);
        prop_assert!(!response.completeness.is_complete());

        let direct = RelayedResponse {
            response,
            grants: Vec::new(),
            receipts: Vec::new(),
        };
        let verified = verify_response(&query, &resp_key.verifying_key().to_bytes(), &direct, issued_at + 5)
            .expect("valid direct response");
        prop_assert!(verified.is_direct());
        prop_assert_eq!(verified.hop_count(), 0);
    }
}
