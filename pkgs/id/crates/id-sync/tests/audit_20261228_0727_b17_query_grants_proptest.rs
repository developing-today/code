//! Property-based tests for `id_sync::federation::slices::b17_query_grants`
//! (Crate Audit 1A, 2026-12-28 07:27 UTC; Refs #4406, Refs #25105).

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, ORIGIN_QUERY_DOMAIN, OriginQuery,
    QueryError, RECEIPT_DOMAIN, RELAY_GRANT_DOMAIN, RESPONSE_DOMAIN, RelayGrant, RelayedResponse,
    ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::{QueryBinding, RequestId};
use proptest::prelude::*;

fn arb_seed() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_scope() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..32)
}

fn arb_completeness() -> impl Strategy<Value = Completeness> {
    prop_oneof![
        Just(Completeness::Unstated),
        Just(Completeness::Partial),
        Just(Completeness::Complete),
    ]
}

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
    fn origin_query_domain_hop_bounds_expiry_and_tamper_invariants(
        origin_seed in arb_seed(),
        nonce in arb_seed(),
        query_digest in arb_seed(),
        scope in arb_scope(),
        issued_at in 1_000u64..100_000,
        ttl in 1u64..50_000,
        max_hops in 1u32..=HOP_CEILING,
        bad_hop_offset in 1u32..16,
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let expires_at = issued_at.saturating_add(ttl);
        let binding = make_binding(query_digest, scope.clone(), issued_at, expires_at, max_hops);
        let query = OriginQuery::sign(&origin_sk, nonce, binding);

        prop_assert!(query.preimage().starts_with(ORIGIN_QUERY_DOMAIN));
        prop_assert_eq!(query.verify(issued_at), Ok(()));
        prop_assert_eq!(query.verify(expires_at.saturating_sub(1)), Ok(()));
        prop_assert_eq!(query.verify(expires_at), Err(QueryError::Expired));
        prop_assert_eq!(QueryError::Expired.as_str(), "expired");

        // Zero or over-ceiling hop bounds fail with QueryError::HopBound.
        let zero_hops = OriginQuery::sign(
            &origin_sk,
            nonce,
            make_binding(query_digest, scope.clone(), issued_at, expires_at, 0),
        );
        prop_assert_eq!(zero_hops.verify(issued_at), Err(QueryError::HopBound));

        let over_hops = OriginQuery::sign(
            &origin_sk,
            nonce,
            make_binding(
                query_digest,
                scope.clone(),
                issued_at,
                expires_at,
                HOP_CEILING.saturating_add(bad_hop_offset),
            ),
        );
        prop_assert_eq!(over_hops.verify(issued_at), Err(QueryError::HopBound));
        prop_assert_eq!(QueryError::HopBound.as_str(), "hop_bound");

        // Inverted / zero-span window fails with QueryError::Expired even before issued_at.
        let zero_span = OriginQuery::sign(
            &origin_sk,
            nonce,
            make_binding(query_digest, scope, issued_at, issued_at, max_hops),
        );
        prop_assert_eq!(
            zero_span.verify(issued_at.saturating_sub(1)),
            Err(QueryError::Expired)
        );

        // Tampering request_id fails with RequestIdMismatch; tampering signature fails with BadSignature.
        let mut bad_id = query.clone();
        bad_id.request_id.0[0] ^= 0xff;
        prop_assert_eq!(bad_id.verify(issued_at), Err(QueryError::RequestIdMismatch));
        prop_assert_eq!(QueryError::RequestIdMismatch.as_str(), "request_id_mismatch");

        let mut bad_sig = query;
        bad_sig.signature[0] ^= 0xff;
        prop_assert_eq!(bad_sig.verify(issued_at), Err(QueryError::BadSignature));
        prop_assert_eq!(QueryError::BadSignature.as_str(), "bad_signature");
    }

    #[test]
    fn relay_grant_chain_depth_expiry_narrowing_and_tamper_invariants(
        origin_seed in arb_seed(),
        r1_seed in arb_seed(),
        r2_seed in arb_seed(),
        r3_seed in arb_seed(),
        nonce in arb_seed(),
        query_digest in arb_seed(),
        scope in arb_scope(),
        issued_at in 1_000u64..100_000,
        delta1 in 10u64..1_000,
        delta2 in 10u64..1_000,
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let r1_sk = SigningKey::from_bytes(&r1_seed);
        let r2_sk = SigningKey::from_bytes(&r2_seed);
        let r3_sk = SigningKey::from_bytes(&r3_seed);

        let r1_pk = r1_sk.verifying_key().to_bytes();
        let r2_pk = r2_sk.verifying_key().to_bytes();
        let r3_pk = r3_sk.verifying_key().to_bytes();

        let exp_query = issued_at.saturating_add(delta1).saturating_add(delta2).saturating_add(10);
        let exp_g1 = issued_at.saturating_add(delta1).saturating_add(delta2);
        let exp_g2 = issued_at.saturating_add(delta1);

        // max_hops = 3 allows 2 relay grants (hop_index 1 and 2); hop_index 3 exceeds bound.
        let query = OriginQuery::sign(
            &origin_sk,
            nonce,
            make_binding(query_digest, scope, issued_at, exp_query, 3),
        );

        let g1 = RelayGrant::issue(&r1_sk, &query, None, r2_pk, exp_g1);
        let g2 = RelayGrant::issue(&r2_sk, &query, Some(&g1), r3_pk, exp_g2);
        prop_assert!(g1.preimage().starts_with(RELAY_GRANT_DOMAIN));

        let verified = verify_chain(&query, &[g1.clone(), g2.clone()], issued_at);
        prop_assert!(verified.is_ok());
        if let Ok(path) = verified {
            prop_assert_eq!(path.depth(), 2);
            prop_assert_eq!(path.holder, Some(r3_pk));
            prop_assert_eq!(path.remaining_hops, 0);
            prop_assert!(!path.can_forward());
            prop_assert!(path.visits(&r1_pk));
            prop_assert!(path.visits(&r2_pk));
        }

        // Adding a 3rd grant hits HopBoundExceeded at index 2.
        let g3 = RelayGrant::issue(&r3_sk, &query, Some(&g2), r1_pk, exp_g2);
        let over_err = verify_chain(&query, &[g1.clone(), g2.clone(), g3], issued_at);
        prop_assert_eq!(over_err.as_ref().err(), Some(&ChainError::HopBoundExceeded { index: 2 }));
        if let Err(err) = over_err {
            prop_assert_eq!(err.as_str(), "hop_bound_exceeded");
            prop_assert_eq!(err.grant_index(), Some(2));
        }

        // Widening expiry beyond parent grant fails with ExpiryWidened at index 1.
        let widened_g2 = RelayGrant::issue(&r2_sk, &query, Some(&g1), r3_pk, exp_g1.saturating_add(1));
        prop_assert_eq!(
            verify_chain(&query, &[g1.clone(), widened_g2], issued_at),
            Err(ChainError::ExpiryWidened { index: 1 })
        );

        // Evaluating at g2's expiry fails with Expired at index 1 while g1 is still live.
        prop_assert_eq!(
            verify_chain(&query, &[g1.clone(), g2.clone()], exp_g2),
            Err(ChainError::Expired { index: 1 })
        );

        // Breaking parent digest linkage fails with BrokenLink at index 1.
        let mut broken_g2 = g2.clone();
        broken_g2.parent_grant_digest = Some([0u8; 32]);
        if broken_g2.parent_grant_digest == Some(g1.digest()) {
            broken_g2.parent_grant_digest = Some([1u8; 32]);
        }
        prop_assert_eq!(
            verify_chain(&query, &[g1.clone(), broken_g2], issued_at),
            Err(ChainError::BrokenLink { index: 1 })
        );

        // Tampering signature fails with BadSignature at index 0.
        let mut bad_sig_g1 = g1;
        bad_sig_g1.signature[0] ^= 0xff;
        prop_assert_eq!(
            verify_chain(&query, &[bad_sig_g1], issued_at),
            Err(ChainError::BadSignature { index: 0 })
        );
    }

    #[test]
    fn direct_and_relayed_response_provenance_and_receipt_invariants(
        origin_seed in arb_seed(),
        r1_seed in arb_seed(),
        r2_seed in arb_seed(),
        resp_seed in arb_seed(),
        imposter_seed in arb_seed(),
        nonce in arb_seed(),
        query_digest in arb_seed(),
        policy_digest in arb_seed(),
        scope in arb_scope(),
        results in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..16), 0..4),
        completeness in arb_completeness(),
        issued_at in 1_000u64..100_000,
    ) {
        prop_assume!(r1_seed != imposter_seed && resp_seed != imposter_seed);

        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let r1_sk = SigningKey::from_bytes(&r1_seed);
        let r2_sk = SigningKey::from_bytes(&r2_seed);
        let resp_sk = SigningKey::from_bytes(&resp_seed);
        let imposter_sk = SigningKey::from_bytes(&imposter_seed);

        let r1_pk = r1_sk.verifying_key().to_bytes();
        let r2_pk = r2_sk.verifying_key().to_bytes();
        let resp_pk = resp_sk.verifying_key().to_bytes();
        let imposter_pk = imposter_sk.verifying_key().to_bytes();

        let expires_at = issued_at.saturating_add(500);
        let query = OriginQuery::sign(
            &origin_sk,
            nonce,
            make_binding(query_digest, scope.clone(), issued_at, expires_at, 4),
        );

        let mut response = SignedResponse {
            request_id: query.request_id,
            responder_id: resp_pk,
            scope: scope.clone(),
            policy_digest,
            completeness,
            results,
            generated_at: issued_at.saturating_add(1),
            signature: [0; 64],
        };
        response.sign(&resp_sk);
        prop_assert!(response.preimage().starts_with(RESPONSE_DOMAIN));
        prop_assert_eq!(completeness.is_complete(), matches!(completeness, Completeness::Complete));

        // 1. Direct response verifies when asked == resp_pk.
        let direct = RelayedResponse {
            response: response.clone(),
            grants: Vec::new(),
            receipts: Vec::new(),
        };
        let direct_ok = verify_response(&query, &resp_pk, &direct, issued_at);
        prop_assert!(direct_ok.is_ok());
        if let Ok(vr) = direct_ok {
            prop_assert!(vr.is_direct());
            prop_assert_eq!(vr.hop_count(), 0);
            prop_assert_eq!(vr.responder, resp_pk);
            prop_assert_eq!(vr.response_digest, response.digest());
        }

        // 2. Relayed 2-hop response verifies with matching grants and receipts.
        let g1 = RelayGrant::issue(&r1_sk, &query, None, r2_pk, expires_at);
        let g2 = RelayGrant::issue(&r2_sk, &query, Some(&g1), resp_pk, expires_at);
        let rc1 = ForwardingReceipt::issue(&r1_sk, &g1, &response, issued_at.saturating_add(2));
        let rc2 = ForwardingReceipt::issue(&r2_sk, &g2, &response, issued_at.saturating_add(3));
        prop_assert!(rc1.preimage().starts_with(RECEIPT_DOMAIN));

        let relayed = RelayedResponse {
            response: response.clone(),
            grants: vec![g1, g2],
            receipts: vec![rc1, rc2],
        };
        let relayed_ok = verify_response(&query, &r1_pk, &relayed, issued_at);
        prop_assert!(relayed_ok.is_ok());
        if let Ok(vr) = relayed_ok {
            prop_assert!(!vr.is_direct());
            prop_assert_eq!(vr.hop_count(), 2);
            prop_assert_eq!(vr.responder, resp_pk);
            prop_assert_eq!(vr.relays, vec![r1_pk, r2_pk]);
            prop_assert_eq!(vr.response_digest, response.digest());
        }

        // 3. Negative provenance checks.
        prop_assert_eq!(
            verify_response(&query, &imposter_pk, &relayed, issued_at),
            Err(ResponseError::NotTheAskedPeer)
        );

        let mut wrong_responder = relayed.clone();
        wrong_responder.response.responder_id = imposter_pk;
        wrong_responder.response.sign(&imposter_sk);
        prop_assert_eq!(
            verify_response(&query, &r1_pk, &wrong_responder, issued_at),
            Err(ResponseError::ResponderMismatch)
        );

        let mut wrong_req = relayed.clone();
        wrong_req.response.request_id = RequestId([query.request_id.0[0] ^ 0xff; 32]);
        prop_assert_eq!(
            verify_response(&query, &r1_pk, &wrong_req, issued_at),
            Err(ResponseError::WrongRequest)
        );

        let mut wrong_scope = relayed.clone();
        wrong_scope.response.scope.push(0x42);
        prop_assert_eq!(
            verify_response(&query, &r1_pk, &wrong_scope, issued_at),
            Err(ResponseError::ScopeMismatch)
        );

        let mut bad_resp_sig = relayed.clone();
        bad_resp_sig.response.signature[0] ^= 0xff;
        prop_assert_eq!(
            verify_response(&query, &r1_pk, &bad_resp_sig, issued_at),
            Err(ResponseError::BadResponderSignature)
        );

        let mut missing_receipt = relayed.clone();
        missing_receipt.receipts.pop();
        prop_assert_eq!(
            verify_response(&query, &r1_pk, &missing_receipt, issued_at),
            Err(ResponseError::ReceiptCount)
        );

        let mut bad_receipt_digest = relayed.clone();
        bad_receipt_digest.receipts[0].response_digest[0] ^= 0xff;
        prop_assert_eq!(
            verify_response(&query, &r1_pk, &bad_receipt_digest, issued_at),
            Err(ResponseError::ReceiptMismatch { index: 0 })
        );

        let mut bad_receipt_sig = relayed;
        bad_receipt_sig.receipts[0].signature[0] ^= 0xff;
        prop_assert_eq!(
            verify_response(&query, &r1_pk, &bad_receipt_sig, issued_at),
            Err(ResponseError::BadReceiptSignature { index: 0 })
        );
        prop_assert_eq!(
            ResponseError::BadReceiptSignature { index: 0 }.as_str(),
            "bad_receipt_signature"
        );
    }
}
