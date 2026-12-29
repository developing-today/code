#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit suite for `id_sync::federation::slices::b17_query_grants` (#10249).

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, OriginQuery, QueryError, RelayGrant,
    SignedResponse, verify_chain,
};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use proptest::prelude::*;

fn valid_binding(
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
        expires_at: issued_at + ttl,
        initial_max_hops: max_hops,
    }
}

proptest! {
    #[test]
    fn origin_query_verify_valid_and_rejects_bounds_expiry_and_tamper(
        seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in proptest::collection::vec(any::<u8>(), 0..32),
        issued_at in 10u64..10_000,
        ttl in 1u64..500,
        max_hops in 1u32..=HOP_CEILING,
        flip_idx in 0usize..64,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let binding = valid_binding(query_digest, scope.clone(), issued_at, ttl, max_hops);
        let q = OriginQuery::sign(&sk, nonce, binding);

        prop_assert_eq!(q.verify(issued_at), Ok(()));
        prop_assert_eq!(q.verify(issued_at + ttl), Err(QueryError::Expired));

        let mut bad_sig = q.clone();
        bad_sig.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(bad_sig.verify(issued_at), Err(QueryError::BadSignature));

        let mut bad_id = q;
        bad_id.request_id.0[0] ^= 0xff;
        prop_assert_eq!(bad_id.verify(issued_at), Err(QueryError::RequestIdMismatch));

        let zero_hops = OriginQuery::sign(&sk, nonce, valid_binding(query_digest, scope.clone(), issued_at, ttl, 0));
        prop_assert_eq!(zero_hops.verify(issued_at), Err(QueryError::HopBound));

        let over_hops = OriginQuery::sign(&sk, nonce, valid_binding(query_digest, scope, issued_at, ttl, HOP_CEILING + 1));
        prop_assert_eq!(over_hops.verify(issued_at), Err(QueryError::HopBound));
    }

    #[test]
    fn verify_chain_valid_multi_hop_and_remaining_hops(
        seed_origin in any::<[u8; 32]>(),
        seed_r1 in any::<[u8; 32]>(),
        seed_r2 in any::<[u8; 32]>(),
        responder in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        issued_at in 10u64..5_000,
        ttl in 10u64..500,
        max_hops in 3u32..=HOP_CEILING,
    ) {
        let sk_origin = SigningKey::from_bytes(&seed_origin);
        let sk_r1 = SigningKey::from_bytes(&seed_r1);
        let sk_r2 = SigningKey::from_bytes(&seed_r2);
        let r1_id = sk_r1.verifying_key().to_bytes();
        let r2_id = sk_r2.verifying_key().to_bytes();

        let binding = valid_binding(query_digest, b"scope/a".to_vec(), issued_at, ttl, max_hops);
        let q = OriginQuery::sign(&sk_origin, nonce, binding);

        let g1 = RelayGrant::issue(&sk_r1, &q, None, r2_id, issued_at + ttl);
        let g2 = RelayGrant::issue(&sk_r2, &q, Some(&g1), responder, issued_at + ttl - 1);

        let path = verify_chain(&q, &[g1, g2], issued_at).unwrap();
        prop_assert_eq!(path.depth(), 2);
        prop_assert_eq!(&path.relays, &vec![r1_id, r2_id]);
        prop_assert_eq!(path.holder, Some(responder));
        prop_assert!(path.visits(&r1_id));
        prop_assert!(path.visits(&r2_id));
        prop_assert_eq!(path.remaining_hops, max_hops - 3);
        prop_assert_eq!(path.can_forward(), max_hops > 3);
    }

    #[test]
    fn verify_chain_rejects_expiry_widening_broken_link_ungranted_and_hop_bound(
        seed_origin in any::<[u8; 32]>(),
        seed_r1 in any::<[u8; 32]>(),
        seed_r2 in any::<[u8; 32]>(),
        seed_rogue in any::<[u8; 32]>(),
        responder in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        issued_at in 10u64..5_000,
        ttl in 10u64..500,
    ) {
        prop_assume!(seed_r2 != seed_rogue);

        let sk_origin = SigningKey::from_bytes(&seed_origin);
        let sk_r1 = SigningKey::from_bytes(&seed_r1);
        let sk_r2 = SigningKey::from_bytes(&seed_r2);
        let sk_rogue = SigningKey::from_bytes(&seed_rogue);
        let r2_id = sk_r2.verifying_key().to_bytes();

        let binding = valid_binding(query_digest, b"scope/b".to_vec(), issued_at, ttl, 3);
        let q = OriginQuery::sign(&sk_origin, nonce, binding);

        let widened = RelayGrant::issue(&sk_r1, &q, None, r2_id, issued_at + ttl + 1);
        let err_widen = verify_chain(&q, &[widened], issued_at).unwrap_err();
        prop_assert_eq!(err_widen, ChainError::ExpiryWidened { index: 0 });
        prop_assert_eq!(err_widen.grant_index(), Some(0));

        let g1 = RelayGrant::issue(&sk_r1, &q, None, r2_id, issued_at + ttl);

        let mut broken = RelayGrant::issue(&sk_r2, &q, Some(&g1), responder, issued_at + ttl);
        broken.parent_grant_digest = Some([0u8; 32]);
        broken.sign(&sk_r2);
        prop_assert_eq!(
            verify_chain(&q, &[g1.clone(), broken], issued_at),
            Err(ChainError::BrokenLink { index: 1 })
        );

        let rogue = RelayGrant::issue(&sk_rogue, &q, Some(&g1), responder, issued_at + ttl);
        prop_assert_eq!(
            verify_chain(&q, &[g1, rogue], issued_at),
            Err(ChainError::RelayNotGranted { index: 1 })
        );

        let tight_q = OriginQuery::sign(
            &sk_origin,
            nonce,
            valid_binding(query_digest, b"scope/b".to_vec(), issued_at, ttl, 1),
        );
        let over = RelayGrant::issue(&sk_r1, &tight_q, None, r2_id, issued_at + ttl);
        prop_assert_eq!(
            verify_chain(&tight_q, &[over], issued_at),
            Err(ChainError::HopBoundExceeded { index: 0 })
        );
    }

    #[test]
    fn signed_response_and_forwarding_receipt_commit_to_fields(
        seed_origin in any::<[u8; 32]>(),
        seed_relay in any::<[u8; 32]>(),
        seed_resp in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 0..32),
    ) {
        let sk_origin = SigningKey::from_bytes(&seed_origin);
        let sk_relay = SigningKey::from_bytes(&seed_relay);
        let sk_resp = SigningKey::from_bytes(&seed_resp);
        let resp_id = sk_resp.verifying_key().to_bytes();

        let q = OriginQuery::sign(&sk_origin, nonce, valid_binding(query_digest, b"s".to_vec(), 10, 100, 3));
        let grant = RelayGrant::issue(&sk_relay, &q, None, resp_id, 100);

        let mut resp = SignedResponse {
            request_id: q.request_id,
            responder_id: resp_id,
            scope: b"s".to_vec(),
            policy_digest,
            completeness: Completeness::Complete,
            results: vec![payload],
            generated_at: 20,
            signature: [0; 64],
        };
        resp.sign(&sk_resp);
        let d_complete = resp.digest();

        let receipt = ForwardingReceipt::issue(&sk_relay, &grant, &resp, 25);
        prop_assert_eq!(receipt.grant_digest, grant.digest());
        prop_assert_eq!(receipt.response_digest, d_complete);

        resp.completeness = Completeness::Partial;
        resp.sign(&sk_resp);
        prop_assert_ne!(resp.digest(), d_complete);
    }
}
