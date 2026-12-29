#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::federation::slices::b17_query_grants`] (Run 122).
//!
//! Covers `OriginQuery::verify` (request id derivation, signature, hop bound,
//! expiry), `verify_chain` (multi-hop linkage, expiry narrowing, hop index,
//! path integrity, signatures), and `verify_response` (direct and relayed
//! end-to-end responder provenance, receipt counts/signatures, and tamper
//! rejection).
//!
//! Refs #10249, #9144.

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
    #[test]
    fn origin_query_verify_enforces_id_signature_hop_bound_and_expiry(
        origin_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        q_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..=24),
        issued_at in 0u64..10_000,
        ttl in 2u64..5_000,
        max_hops in 1u32..=HOP_CEILING,
        sig_flip in 0usize..64,
        id_flip in 0usize..32,
    ) {
        let key = SigningKey::from_bytes(&origin_seed);
        let expires_at = issued_at + ttl;
        let query = OriginQuery::sign(
            &key,
            nonce,
            make_binding(q_digest, scope.clone(), issued_at, expires_at, max_hops),
        );

        // Valid before expiry.
        prop_assert_eq!(query.verify(issued_at), Ok(()));
        prop_assert_eq!(query.verify(expires_at - 1), Ok(()));
        // Expired at exact boundary.
        prop_assert_eq!(query.verify(expires_at), Err(QueryError::Expired));
        prop_assert!(!QueryError::Expired.as_str().is_empty());

        // Corrupted request_id -> RequestIdMismatch.
        let mut bad_id = query.clone();
        bad_id.request_id.0[id_flip] ^= 0x01;
        prop_assert_eq!(bad_id.verify(issued_at), Err(QueryError::RequestIdMismatch));

        // Corrupted signature -> BadSignature.
        let mut bad_sig = query;
        bad_sig.signature[sig_flip] ^= 0x01;
        prop_assert_eq!(bad_sig.verify(issued_at), Err(QueryError::BadSignature));

        // Zero or over-ceiling hop bound -> HopBound.
        let zero_hops = OriginQuery::sign(
            &key,
            nonce,
            make_binding(q_digest, scope.clone(), issued_at, expires_at, 0),
        );
        prop_assert_eq!(zero_hops.verify(issued_at), Err(QueryError::HopBound));

        let over_hops = OriginQuery::sign(
            &key,
            nonce,
            make_binding(q_digest, scope, issued_at, expires_at, HOP_CEILING + 1),
        );
        prop_assert_eq!(over_hops.verify(issued_at), Err(QueryError::HopBound));
    }

    #[test]
    fn verify_chain_enforces_depth_expiry_narrowing_linkage_and_signatures(
        origin_seed in any::<[u8; 32]>(),
        r1_seed in any::<[u8; 32]>(),
        r2_seed in any::<[u8; 32]>(),
        resp_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        q_digest in any::<[u8; 32]>(),
        issued_at in 0u64..10_000,
        ttl in 20u64..5_000,
        max_hops in 3u32..=HOP_CEILING,
        sig_flip in 0usize..64,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let r1_key = SigningKey::from_bytes(&r1_seed);
        let r2_key = SigningKey::from_bytes(&r2_seed);
        let resp_key = SigningKey::from_bytes(&resp_seed);
        let r1_pk = r1_key.verifying_key().to_bytes();
        let r2_pk = r2_key.verifying_key().to_bytes();
        let resp_pk = resp_key.verifying_key().to_bytes();
        prop_assume!(r1_pk != r2_pk && r2_pk != resp_pk && r1_pk != resp_pk);

        let q_exp = issued_at + ttl;
        let query = OriginQuery::sign(
            &origin_key,
            nonce,
            make_binding(q_digest, b"scope/b17".to_vec(), issued_at, q_exp, max_hops),
        );

        let g1_exp = q_exp - 2;
        let g2_exp = g1_exp - 2;
        let g1 = RelayGrant::issue(&r1_key, &query, None, r2_pk, g1_exp);
        let g2 = RelayGrant::issue(&r2_key, &query, Some(&g1), resp_pk, g2_exp);

        let now = issued_at + 1;
        let path = verify_chain(&query, &[g1.clone(), g2.clone()], now).unwrap();
        prop_assert_eq!(path.depth(), 2);
        prop_assert_eq!(path.relays.clone(), vec![r1_pk, r2_pk]);
        prop_assert_eq!(path.holder, Some(resp_pk));
        prop_assert_eq!(path.remaining_hops, max_hops - 3);
        prop_assert_eq!(path.can_forward(), path.remaining_hops > 0);
        prop_assert!(path.visits(&r1_pk));
        prop_assert!(path.visits(&r2_pk));
        prop_assert!(!path.visits(&resp_pk));

        // Expired at exact g2_exp boundary -> Expired at index 1.
        let exp_err = verify_chain(&query, &[g1.clone(), g2.clone()], g2_exp).unwrap_err();
        prop_assert_eq!(exp_err, ChainError::Expired { index: 1 });
        prop_assert_eq!(exp_err.grant_index(), Some(1));
        prop_assert!(!exp_err.as_str().is_empty());

        // Widening expiry past parent -> ExpiryWidened at index 1.
        let mut widened = g2.clone();
        widened.expires_at = g1_exp + 1;
        widened.sign(&r2_key);
        prop_assert_eq!(
            verify_chain(&query, &[g1.clone(), widened], now),
            Err(ChainError::ExpiryWidened { index: 1 })
        );

        // Broken parent digest link -> BrokenLink at index 1.
        let mut broken = g2.clone();
        broken.parent_grant_digest = Some([0xAB; 32]);
        broken.sign(&r2_key);
        prop_assert_eq!(
            verify_chain(&query, &[g1.clone(), broken], now),
            Err(ChainError::BrokenLink { index: 1 })
        );

        // Wrong hop index -> HopIndex at index 1.
        let mut bad_hop = g2.clone();
        bad_hop.hop_index = 1;
        bad_hop.sign(&r2_key);
        prop_assert_eq!(
            verify_chain(&query, &[g1.clone(), bad_hop], now),
            Err(ChainError::HopIndex { index: 1 })
        );

        // Tampered grant signature -> BadSignature at index 0.
        let mut bad_sig = g1;
        bad_sig.signature[sig_flip] ^= 0x01;
        prop_assert_eq!(
            verify_chain(&query, &[bad_sig, g2], now),
            Err(ChainError::BadSignature { index: 0 })
        );
    }

    #[test]
    fn verify_response_direct_and_relayed_enforces_provenance_and_receipts(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        resp_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        q_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        result_bytes in prop::collection::vec(any::<u8>(), 0..=32),
        completeness_tag in 0u8..3u8,
        issued_at in 0u64..10_000,
        ttl in 10u64..5_000,
        sig_flip in 0usize..64,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let resp_key = SigningKey::from_bytes(&resp_seed);
        let relay_pk = relay_key.verifying_key().to_bytes();
        let resp_pk = resp_key.verifying_key().to_bytes();
        prop_assume!(relay_pk != resp_pk);

        let completeness = match completeness_tag {
            0 => Completeness::Unstated,
            1 => Completeness::Partial,
            _ => Completeness::Complete,
        };
        prop_assert!(!completeness.as_str().is_empty());
        prop_assert_eq!(completeness.is_complete(), completeness == Completeness::Complete);

        let q_exp = issued_at + ttl;
        let scope = b"scope/provenance".to_vec();
        let query = OriginQuery::sign(
            &origin_key,
            nonce,
            make_binding(q_digest, scope.clone(), issued_at, q_exp, 4),
        );
        let now = issued_at + 1;

        let mut response = SignedResponse {
            request_id: query.request_id,
            responder_id: resp_pk,
            scope,
            policy_digest,
            completeness,
            results: vec![result_bytes],
            generated_at: now,
            signature: [0; 64],
        };
        response.sign(&resp_key);

        // Direct response verifies cleanly.
        let direct = RelayedResponse {
            response: response.clone(),
            grants: vec![],
            receipts: vec![],
        };
        let verified_direct = verify_response(&query, &resp_pk, &direct, now).unwrap();
        prop_assert!(verified_direct.is_direct());
        prop_assert_eq!(verified_direct.hop_count(), 0);
        prop_assert_eq!(verified_direct.responder, resp_pk);
        prop_assert_eq!(verified_direct.response_digest, response.digest());

        // Relayed 1-hop response verifies cleanly.
        let g1 = RelayGrant::issue(&relay_key, &query, None, resp_pk, q_exp);
        let r1 = ForwardingReceipt::issue(&relay_key, &g1, &response, now);
        let relayed = RelayedResponse {
            response: response.clone(),
            grants: vec![g1.clone()],
            receipts: vec![r1.clone()],
        };
        let verified_relayed = verify_response(&query, &relay_pk, &relayed, now).unwrap();
        prop_assert!(!verified_relayed.is_direct());
        prop_assert_eq!(verified_relayed.hop_count(), 1);
        prop_assert_eq!(verified_relayed.relays, vec![relay_pk]);
        prop_assert_eq!(verified_relayed.responder, resp_pk);

        // Asking a different peer than the first relay -> NotTheAskedPeer.
        prop_assert_eq!(
            verify_response(&query, &resp_pk, &relayed, now),
            Err(ResponseError::NotTheAskedPeer)
        );
        prop_assert!(!ResponseError::NotTheAskedPeer.as_str().is_empty());

        // Missing receipt -> ReceiptCount.
        let missing_rcpt = RelayedResponse {
            response: response.clone(),
            grants: vec![g1.clone()],
            receipts: vec![],
        };
        prop_assert_eq!(
            verify_response(&query, &relay_pk, &missing_rcpt, now),
            Err(ResponseError::ReceiptCount)
        );

        // Scope mismatch (re-signed by responder) -> ScopeMismatch.
        let mut wrong_scope = response.clone();
        wrong_scope.scope = b"scope/other".to_vec();
        wrong_scope.sign(&resp_key);
        let wrong_scope_direct = RelayedResponse {
            response: wrong_scope,
            grants: vec![],
            receipts: vec![],
        };
        prop_assert_eq!(
            verify_response(&query, &resp_pk, &wrong_scope_direct, now),
            Err(ResponseError::ScopeMismatch)
        );

        // Tampered responder signature -> BadResponderSignature.
        let mut bad_resp = response;
        bad_resp.signature[sig_flip] ^= 0x01;
        let bad_resp_direct = RelayedResponse {
            response: bad_resp,
            grants: vec![],
            receipts: vec![],
        };
        prop_assert_eq!(
            verify_response(&query, &resp_pk, &bad_resp_direct, now),
            Err(ResponseError::BadResponderSignature)
        );

        // Tampered receipt signature -> BadReceiptSignature { index: 0 }.
        let mut bad_rcpt = r1;
        bad_rcpt.signature[sig_flip] ^= 0x01;
        let bad_rcpt_relayed = RelayedResponse {
            response: direct.response,
            grants: vec![g1],
            receipts: vec![bad_rcpt],
        };
        prop_assert_eq!(
            verify_response(&query, &relay_pk, &bad_rcpt_relayed, now),
            Err(ResponseError::BadReceiptSignature { index: 0 })
        );
    }
}
