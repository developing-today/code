//! Property-based audit suite for `id_sync::federation::slices::b17_query_grants`
//! (Run 159, Refs #10249).
//!
//! Covers `OriginQuery` verification (request-id derivation, signature, hop bounds,
//! validity window), `RelayGrant` chain verification (depth, remaining hops, expiry
//! narrowing, link/signature tamper detection, hop-bound enforcement), `verify_response`
//! end-to-end direct and relayed provenance with `ForwardingReceipt` binding, and
//! error-label uniqueness.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, ORIGIN_QUERY_DOMAIN, OriginQuery,
    QueryError, RECEIPT_DOMAIN, RELAY_GRANT_DOMAIN, RESPONSE_DOMAIN, RelayGrant, RelayedResponse,
    ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use proptest::prelude::*;

fn make_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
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

fn make_signed_response(
    key: &SigningKey,
    query: &OriginQuery,
    scope: Vec<u8>,
    policy_digest: [u8; 32],
    completeness: Completeness,
    results: Vec<Vec<u8>>,
    generated_at: u64,
) -> SignedResponse {
    let mut resp = SignedResponse {
        request_id: query.request_id,
        responder_id: key.verifying_key().to_bytes(),
        scope,
        policy_digest,
        completeness,
        results,
        generated_at,
        signature: [0; 64],
    };
    resp.sign(key);
    resp
}

proptest! {
    #[test]
    fn origin_query_verify_enforces_id_signature_hop_bound_and_window(
        seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        q_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..=24),
        issued_at in 10_u64..=100_000_u64,
        span in 1_u64..=10_000_u64,
        max_hops in 1_u32..=HOP_CEILING,
    ) {
        let key = make_key(seed);
        let expires_at = issued_at + span;
        let query = OriginQuery::sign(
            &key,
            nonce,
            make_binding(q_digest, scope.clone(), issued_at, expires_at, max_hops),
        );

        prop_assert!(query.preimage().starts_with(ORIGIN_QUERY_DOMAIN));
        prop_assert_eq!(query.verify(issued_at), Ok(()));
        prop_assert_eq!(query.verify(expires_at - 1), Ok(()));
        prop_assert_eq!(query.verify(expires_at), Err(QueryError::Expired));

        // Corrupted request_id fails before signature check.
        let mut bad_id = query.clone();
        bad_id.request_id.0[0] ^= 0xFF;
        prop_assert_eq!(bad_id.verify(issued_at), Err(QueryError::RequestIdMismatch));

        // Corrupted signature fails with BadSignature.
        let mut bad_sig = query;
        bad_sig.signature[0] ^= 0x80;
        prop_assert_eq!(bad_sig.verify(issued_at), Err(QueryError::BadSignature));

        // Zero or above-ceiling hop bounds fail with HopBound.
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
    fn verify_chain_enforces_depth_expiry_narrowing_and_tamper_detection(
        origin_seed in any::<[u8; 32]>(),
        relay1_seed in any::<[u8; 32]>(),
        relay2_seed in any::<[u8; 32]>(),
        resp_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        q_digest in any::<[u8; 32]>(),
        max_hops in 3_u32..=HOP_CEILING,
        narrow1 in 0_u64..=100_u64,
        narrow2 in 0_u64..=100_u64,
    ) {
        prop_assume!(relay1_seed != relay2_seed);
        let origin = make_key(origin_seed);
        let relay1 = make_key(relay1_seed);
        let relay2 = make_key(relay2_seed);
        let responder = make_key(resp_seed);
        let r1_pk = relay1.verifying_key().to_bytes();
        let r2_pk = relay2.verifying_key().to_bytes();
        let resp_pk = responder.verifying_key().to_bytes();

        let issued_at = 1_000_u64;
        let query_exp = 2_000_u64;
        let g1_exp = query_exp - narrow1;
        let g2_exp = g1_exp - narrow2;

        let query = OriginQuery::sign(
            &origin,
            nonce,
            make_binding(q_digest, b"world:chain".to_vec(), issued_at, query_exp, max_hops),
        );
        let g1 = RelayGrant::issue(&relay1, &query, None, r2_pk, g1_exp);
        let g2 = RelayGrant::issue(&relay2, &query, Some(&g1), resp_pk, g2_exp);

        prop_assert!(g1.preimage().starts_with(RELAY_GRANT_DOMAIN));
        let path = verify_chain(&query, &[g1.clone(), g2.clone()], issued_at)
            .map_err(|err| TestCaseError::fail(format!("valid 2-hop chain failed: {err:?}")))?;
        prop_assert_eq!(path.depth(), 2);
        prop_assert_eq!(path.holder, Some(resp_pk));
        prop_assert_eq!(path.remaining_hops, max_hops - 3);
        prop_assert_eq!(path.can_forward(), max_hops > 3);
        prop_assert!(path.visits(&r1_pk));
        prop_assert!(path.visits(&r2_pk));

        // Widening g2's expiry past g1's expiry must fail with ExpiryWidened { index: 1 }.
        let widened_g2 = RelayGrant::issue(&relay2, &query, Some(&g1), resp_pk, g1_exp + 1);
        prop_assert_eq!(
            verify_chain(&query, &[g1.clone(), widened_g2], issued_at),
            Err(ChainError::ExpiryWidened { index: 1 })
        );

        // Corrupting g2's parent digest must fail with BrokenLink { index: 1 }.
        let mut broken_g2 = g2.clone();
        broken_g2.parent_grant_digest = Some([0xAA; 32]);
        prop_assert_eq!(
            verify_chain(&query, &[g1.clone(), broken_g2], issued_at),
            Err(ChainError::BrokenLink { index: 1 })
        );

        // Corrupting g2's signature must fail with BadSignature { index: 1 }.
        let mut bad_sig_g2 = g2;
        bad_sig_g2.signature[0] ^= 0x01;
        prop_assert_eq!(
            verify_chain(&query, &[g1, bad_sig_g2], issued_at),
            Err(ChainError::BadSignature { index: 1 })
        );

        // A query with max_hops == 2 must reject a 2nd relay grant with HopBoundExceeded { index: 1 }.
        let tight_query = OriginQuery::sign(
            &origin,
            nonce,
            make_binding(q_digest, b"world:chain".to_vec(), issued_at, query_exp, 2),
        );
        let tg1 = RelayGrant::issue(&relay1, &tight_query, None, r2_pk, g1_exp);
        let tg2 = RelayGrant::issue(&relay2, &tight_query, Some(&tg1), resp_pk, g2_exp);
        prop_assert_eq!(
            verify_chain(&tight_query, &[tg1, tg2], issued_at),
            Err(ChainError::HopBoundExceeded { index: 1 })
        );
    }

    #[test]
    fn verify_response_checks_direct_and_relayed_provenance_and_receipts(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        resp_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        q_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..=16),
        payload in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        prop_assume!(relay_seed != other_seed);
        prop_assume!(relay_seed != resp_seed);

        let origin = make_key(origin_seed);
        let relay = make_key(relay_seed);
        let responder = make_key(resp_seed);
        let other = make_key(other_seed);

        let relay_pk = relay.verifying_key().to_bytes();
        let resp_pk = responder.verifying_key().to_bytes();
        let other_pk = other.verifying_key().to_bytes();

        let query = OriginQuery::sign(
            &origin,
            nonce,
            make_binding(q_digest, scope.clone(), 100, 1_000, 3),
        );

        // Direct response (no grants, no receipts).
        let direct_resp = make_signed_response(
            &responder,
            &query,
            scope.clone(),
            policy_digest,
            Completeness::Complete,
            vec![payload.clone()],
            150,
        );
        prop_assert!(direct_resp.preimage().starts_with(RESPONSE_DOMAIN));
        let direct = RelayedResponse {
            response: direct_resp.clone(),
            grants: Vec::new(),
            receipts: Vec::new(),
        };
        let verified_direct = verify_response(&query, &resp_pk, &direct, 200)
            .map_err(|err| TestCaseError::fail(format!("direct verify failed: {err:?}")))?;
        prop_assert!(verified_direct.is_direct());
        prop_assert_eq!(verified_direct.hop_count(), 0);
        prop_assert_eq!(verified_direct.responder, resp_pk);

        // Relayed 1-hop response with matching ForwardingReceipt.
        let grant = RelayGrant::issue(&relay, &query, None, resp_pk, 900);
        let receipt = ForwardingReceipt::issue(&relay, &grant, &direct_resp, 160);
        prop_assert!(receipt.preimage().starts_with(RECEIPT_DOMAIN));

        let relayed = RelayedResponse {
            response: direct_resp.clone(),
            grants: vec![grant.clone()],
            receipts: vec![receipt.clone()],
        };
        let verified_relayed = verify_response(&query, &relay_pk, &relayed, 200)
            .map_err(|err| TestCaseError::fail(format!("relayed verify failed: {err:?}")))?;
        prop_assert!(!verified_relayed.is_direct());
        prop_assert_eq!(verified_relayed.hop_count(), 1);
        prop_assert_eq!(verified_relayed.responder, resp_pk);
        prop_assert_eq!(verified_relayed.relays, vec![relay_pk]);

        // Asking a different peer fails with NotTheAskedPeer.
        prop_assert_eq!(
            verify_response(&query, &other_pk, &relayed, 200),
            Err(ResponseError::NotTheAskedPeer)
        );

        // Missing receipt fails with ReceiptCount.
        let no_receipt = RelayedResponse {
            response: direct_resp.clone(),
            grants: vec![grant.clone()],
            receipts: Vec::new(),
        };
        prop_assert_eq!(
            verify_response(&query, &relay_pk, &no_receipt, 200),
            Err(ResponseError::ReceiptCount)
        );

        // Corrupting receipt signature fails with BadReceiptSignature { index: 0 }.
        let mut bad_receipt = receipt;
        bad_receipt.signature[0] ^= 0xFF;
        let bad_receipt_relayed = RelayedResponse {
            response: direct_resp.clone(),
            grants: vec![grant.clone()],
            receipts: vec![bad_receipt],
        };
        prop_assert_eq!(
            verify_response(&query, &relay_pk, &bad_receipt_relayed, 200),
            Err(ResponseError::BadReceiptSignature { index: 0 })
        );

        // Wrong scope fails with ScopeMismatch.
        let mut wrong_scope = scope;
        wrong_scope.push(b'x');
        let bad_scope_resp = make_signed_response(
            &responder,
            &query,
            wrong_scope,
            policy_digest,
            Completeness::Partial,
            vec![payload],
            150,
        );
        let bad_scope_receipt = ForwardingReceipt::issue(&relay, &grant, &bad_scope_resp, 160);
        let bad_scope_relayed = RelayedResponse {
            response: bad_scope_resp,
            grants: vec![grant],
            receipts: vec![bad_scope_receipt],
        };
        prop_assert_eq!(
            verify_response(&query, &relay_pk, &bad_scope_relayed, 200),
            Err(ResponseError::ScopeMismatch)
        );
    }
}

#[test]
fn b17_error_and_completeness_labels_are_unique() {
    let q_labels = [
        QueryError::RequestIdMismatch.as_str(),
        QueryError::BadSignature.as_str(),
        QueryError::HopBound.as_str(),
        QueryError::Expired.as_str(),
    ];
    assert_eq!(q_labels.into_iter().collect::<BTreeSet<_>>().len(), 4);

    let c_labels = [
        ChainError::Query(QueryError::Expired).as_str(),
        ChainError::WrongRequest { index: 0 }.as_str(),
        ChainError::WrongOriginQuery { index: 0 }.as_str(),
        ChainError::BrokenLink { index: 0 }.as_str(),
        ChainError::RelayNotGranted { index: 0 }.as_str(),
        ChainError::HopIndex { index: 0 }.as_str(),
        ChainError::PathMismatch { index: 0 }.as_str(),
        ChainError::HopBoundExceeded { index: 0 }.as_str(),
        ChainError::ExpiryWidened { index: 0 }.as_str(),
        ChainError::Expired { index: 0 }.as_str(),
        ChainError::BadSignature { index: 0 }.as_str(),
    ];
    assert_eq!(c_labels.into_iter().collect::<BTreeSet<_>>().len(), 11);

    let r_labels = [
        ResponseError::Chain(ChainError::Expired { index: 0 }).as_str(),
        ResponseError::NotTheAskedPeer.as_str(),
        ResponseError::ResponderMismatch.as_str(),
        ResponseError::WrongRequest.as_str(),
        ResponseError::ScopeMismatch.as_str(),
        ResponseError::BadResponderSignature.as_str(),
        ResponseError::ReceiptCount.as_str(),
        ResponseError::ReceiptMismatch { index: 0 }.as_str(),
        ResponseError::BadReceiptSignature { index: 0 }.as_str(),
    ];
    assert_eq!(r_labels.into_iter().collect::<BTreeSet<_>>().len(), 9);

    let comp = [
        Completeness::Unstated.as_str(),
        Completeness::Partial.as_str(),
        Completeness::Complete.as_str(),
    ];
    assert_eq!(comp.into_iter().collect::<BTreeSet<_>>().len(), 3);
    assert!(Completeness::Complete.is_complete());
    assert!(!Completeness::Partial.is_complete());
}
