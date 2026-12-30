//! Property-based tests for `b17_query_grants` (Refs #10249, Refs #4406).

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, OriginQuery, QueryError, RelayGrant,
    RelayedResponse, ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use proptest::prelude::*;

fn valid_binding(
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
    fn origin_query_verify_roundtrips_and_enforces_hop_expiry_and_signature(
        seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        q_digest in any::<[u8; 32]>(),
        scope in proptest::collection::vec(any::<u8>(), 1..=24),
        issued_at in 0u64..10_000u64,
        ttl in 1u64..10_000u64,
        max_hops in 1u32..=HOP_CEILING,
        flip_idx in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let origin_key = SigningKey::from_bytes(&seed);
        let binding = valid_binding(q_digest, scope, issued_at, ttl, max_hops);
        let query = OriginQuery::sign(&origin_key, nonce, binding.clone());

        prop_assert_eq!(query.verify(issued_at), Ok(()));
        prop_assert_eq!(query.verify(binding.expires_at), Err(QueryError::Expired));

        let mut bad_id = query.clone();
        bad_id.request_id.0[0] ^= 0x01;
        prop_assert_eq!(bad_id.verify(issued_at), Err(QueryError::RequestIdMismatch));

        let mut bad_sig = query;
        if let Some(byte) = bad_sig.signature.get_mut(flip_idx) {
            *byte ^= flip_mask;
        }
        prop_assert_eq!(bad_sig.verify(issued_at), Err(QueryError::BadSignature));

        let zero_hop_binding = valid_binding(q_digest, vec![1], issued_at, ttl, 0);
        let zero_hop_q = OriginQuery::sign(&origin_key, nonce, zero_hop_binding);
        prop_assert_eq!(zero_hop_q.verify(issued_at), Err(QueryError::HopBound));

        let over_hop_binding = valid_binding(
            q_digest,
            vec![1],
            issued_at,
            ttl,
            HOP_CEILING.saturating_add(1),
        );
        let over_hop_q = OriginQuery::sign(&origin_key, nonce, over_hop_binding);
        prop_assert_eq!(over_hop_q.verify(issued_at), Err(QueryError::HopBound));
    }

    #[test]
    fn relay_grant_chain_verifies_and_rejects_expiry_widening_and_hop_overflow(
        origin_seed in any::<[u8; 32]>(),
        r1_seed in any::<[u8; 32]>(),
        r2_seed in any::<[u8; 32]>(),
        resp_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        q_digest in any::<[u8; 32]>(),
        scope in proptest::collection::vec(any::<u8>(), 1..=16),
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let r1_key = SigningKey::from_bytes(&r1_seed);
        let r2_key = SigningKey::from_bytes(&r2_seed);
        let resp_key = SigningKey::from_bytes(&resp_seed);

        let r1_pub = r1_key.verifying_key().to_bytes();
        let r2_pub = r2_key.verifying_key().to_bytes();
        let resp_pub = resp_key.verifying_key().to_bytes();

        let binding = valid_binding(q_digest, scope, 100, 500, 3);
        let query = OriginQuery::sign(&origin_key, nonce, binding);

        let g1 = RelayGrant::issue(&r1_key, &query, None, r2_pub, 500);
        let g2 = RelayGrant::issue(&r2_key, &query, Some(&g1), resp_pub, 400);

        let verified = verify_chain(&query, &[g1.clone(), g2.clone()], 200);
        match verified {
            Ok(path) => {
                prop_assert_eq!(path.depth(), 2);
                prop_assert_eq!(&path.relays, &vec![r1_pub, r2_pub]);
                prop_assert_eq!(&path.holder, &Some(resp_pub));
                prop_assert_eq!(path.remaining_hops, 0);
                prop_assert!(!path.can_forward());
                prop_assert!(path.visits(&r1_pub));
                prop_assert!(path.visits(&r2_pub));
            }
            Err(err) => {
                prop_assert!(false, "valid 2-hop chain must verify, got {err:?}");
                return Ok(());
            }
        }

        let widened = RelayGrant::issue(&r2_key, &query, Some(&g1), resp_pub, 550);
        prop_assert_eq!(
            verify_chain(&query, &[g1.clone(), widened], 200),
            Err(ChainError::ExpiryWidened { index: 1 })
        );

        let g3 = RelayGrant::issue(&resp_key, &query, Some(&g2), resp_pub, 350);
        prop_assert_eq!(
            verify_chain(&query, &[g1, g2, g3], 200),
            Err(ChainError::HopBoundExceeded { index: 2 })
        );
    }

    #[test]
    fn verify_response_enforces_direct_and_relayed_provenance(
        origin_seed in any::<[u8; 32]>(),
        r1_seed in any::<[u8; 32]>(),
        resp_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        q_digest in any::<[u8; 32]>(),
        scope in proptest::collection::vec(any::<u8>(), 1..=16),
        policy_digest in any::<[u8; 32]>(),
        results in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..=16), 0..=4),
        completeness_idx in 0u8..3u8,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let r1_key = SigningKey::from_bytes(&r1_seed);
        let resp_key = SigningKey::from_bytes(&resp_seed);

        let r1_pub = r1_key.verifying_key().to_bytes();
        let resp_pub = resp_key.verifying_key().to_bytes();

        let completeness = match completeness_idx {
            0 => Completeness::Unstated,
            1 => Completeness::Partial,
            _ => Completeness::Complete,
        };

        let binding = valid_binding(q_digest, scope.clone(), 100, 500, 2);
        let query = OriginQuery::sign(&origin_key, nonce, binding);

        let mut response = SignedResponse {
            request_id: query.request_id,
            responder_id: resp_pub,
            scope: scope.clone(),
            policy_digest,
            completeness,
            results,
            generated_at: 150,
            signature: [0u8; 64],
        };
        response.sign(&resp_key);

        let direct_relayed = RelayedResponse {
            response: response.clone(),
            grants: Vec::new(),
            receipts: Vec::new(),
        };
        let direct_ok = verify_response(&query, &resp_pub, &direct_relayed, 200);
        match direct_ok {
            Ok(v) => {
                prop_assert!(v.is_direct());
                prop_assert_eq!(v.hop_count(), 0);
                prop_assert_eq!(v.responder, resp_pub);
                prop_assert_eq!(v.response_digest, response.digest());
            }
            Err(err) => {
                prop_assert!(false, "direct response must verify, got {err:?}");
                return Ok(());
            }
        }

        let g1 = RelayGrant::issue(&r1_key, &query, None, resp_pub, 450);
        let rcpt1 = ForwardingReceipt::issue(&r1_key, &g1, &response, 180);
        let relayed = RelayedResponse {
            response: response.clone(),
            grants: vec![g1.clone()],
            receipts: vec![rcpt1.clone()],
        };
        let relayed_ok = verify_response(&query, &r1_pub, &relayed, 200);
        match relayed_ok {
            Ok(v) => {
                prop_assert!(!v.is_direct());
                prop_assert_eq!(v.hop_count(), 1);
                prop_assert_eq!(v.responder, resp_pub);
                prop_assert_eq!(v.relays, vec![r1_pub]);
                prop_assert_eq!(v.response_digest, response.digest());
            }
            Err(err) => {
                prop_assert!(false, "1-hop relayed response must verify, got {err:?}");
                return Ok(());
            }
        }

        let missing_rcpt = RelayedResponse {
            response: response.clone(),
            grants: vec![g1.clone()],
            receipts: Vec::new(),
        };
        prop_assert_eq!(
            verify_response(&query, &r1_pub, &missing_rcpt, 200),
            Err(ResponseError::ReceiptCount)
        );

        let mut bad_scope_resp = response;
        bad_scope_resp.scope.push(0xFF);
        bad_scope_resp.sign(&resp_key);
        let bad_scope_rcpt = ForwardingReceipt::issue(&r1_key, &g1, &bad_scope_resp, 180);
        let bad_scope_relayed = RelayedResponse {
            response: bad_scope_resp,
            grants: vec![g1],
            receipts: vec![bad_scope_rcpt],
        };
        prop_assert_eq!(
            verify_response(&query, &r1_pub, &bad_scope_relayed, 200),
            Err(ResponseError::ScopeMismatch)
        );
    }
}
