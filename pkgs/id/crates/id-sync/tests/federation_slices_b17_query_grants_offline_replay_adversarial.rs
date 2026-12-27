//! Defensive offline-replay adversarial verification tests for
//! `id_sync::federation::slices::b17_query_grants` (Refs #10249, #9144).
//!
//! Exercises origin-query binding/hop/expiry fail-closed gates, multi-hop
//! `RelayGrant` chain integrity (wrong request, wrong origin digest, broken
//! parent link, unauthorized relay, hop-index/path tamper, hop-bound overflow,
//! expiry widening, expiry boundary, bad signature), and direct + relayed
//! `verify_response` end-to-end responder provenance and receipt verification.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, OriginQuery, QueryError, RelayGrant,
    RelayedResponse, ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::{PeerKey, QueryBinding, RequestId};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn peer_key(seed: u8) -> PeerKey {
    signing_key(seed).verifying_key().to_bytes()
}

fn sample_binding(issued_at: u64, expires_at: u64, initial_max_hops: u32) -> QueryBinding {
    QueryBinding {
        query_digest: [0x33; 32],
        scope: b"world:offline-replay".to_vec(),
        issued_at,
        expires_at,
        initial_max_hops,
    }
}

fn signed_response_for(
    query: &OriginQuery,
    responder: &SigningKey,
    scope: Vec<u8>,
    results: Vec<Vec<u8>>,
) -> SignedResponse {
    let mut response = SignedResponse {
        request_id: query.request_id,
        responder_id: responder.verifying_key().to_bytes(),
        scope,
        policy_digest: [0x77; 32],
        completeness: Completeness::Complete,
        results,
        generated_at: 250,
        signature: [0u8; 64],
    };
    response.sign(responder);
    response
}

#[test]
fn offline_replay_origin_query_rejects_id_sig_hop_and_expiry_forgeries() {
    let origin = signing_key(1);

    // Valid inclusive-start, exclusive-end window.
    let valid = OriginQuery::sign(&origin, [0x10; 32], sample_binding(100, 1_000, 3));
    assert_eq!(valid.verify(100), Ok(()));
    assert_eq!(valid.verify(999), Ok(()));
    assert_eq!(valid.verify(1_000), Err(QueryError::Expired));

    // Inverted and zero-length windows fail closed.
    let inverted = OriginQuery::sign(&origin, [0x11; 32], sample_binding(500, 400, 2));
    assert_eq!(inverted.verify(300), Err(QueryError::Expired));
    let zero_span = OriginQuery::sign(&origin, [0x12; 32], sample_binding(500, 500, 2));
    assert_eq!(zero_span.verify(499), Err(QueryError::Expired));

    // Hop bounds 0 and HOP_CEILING + 1 fail closed.
    let zero_hops = OriginQuery::sign(&origin, [0x13; 32], sample_binding(100, 1_000, 0));
    assert_eq!(zero_hops.verify(200), Err(QueryError::HopBound));
    let over_hops = OriginQuery::sign(
        &origin,
        [0x14; 32],
        sample_binding(100, 1_000, HOP_CEILING + 1),
    );
    assert_eq!(over_hops.verify(200), Err(QueryError::HopBound));

    // Tampering request_id fails with RequestIdMismatch.
    let mut bad_id = valid.clone();
    bad_id.request_id = RequestId([0xFF; 32]);
    assert_eq!(bad_id.verify(200), Err(QueryError::RequestIdMismatch));

    // Flipping a single signature bit fails with BadSignature.
    let mut bad_sig = valid;
    bad_sig.signature[0] ^= 0x01;
    assert_eq!(bad_sig.verify(200), Err(QueryError::BadSignature));
}

#[test]
fn offline_replay_verify_chain_rejects_structural_and_temporal_tampering() {
    let origin = signing_key(10);
    let relay1 = signing_key(11);
    let relay2 = signing_key(12);
    let responder = signing_key(13);
    let outsider = signing_key(14);

    let query = OriginQuery::sign(&origin, [0x20; 32], sample_binding(100, 1_000, 3));
    let g0 = RelayGrant::issue(&relay1, &query, None, peer_key(12), 900);
    let g1 = RelayGrant::issue(&relay2, &query, Some(&g0), peer_key(13), 800);

    // Valid 2-hop chain reaches depth 2 with 0 remaining hops.
    let path = verify_chain(&query, &[g0.clone(), g1.clone()], 200).unwrap();
    assert_eq!(path.depth(), 2);
    assert_eq!(path.holder, Some(peer_key(13)));
    assert_eq!(path.remaining_hops, 0);
    assert!(!path.can_forward());
    assert!(path.visits(&peer_key(11)));
    assert!(path.visits(&peer_key(12)));

    // Wrong request_id on grant 1.
    let mut wrong_req = g1.clone();
    wrong_req.request_id = RequestId([0xEE; 32]);
    wrong_req.sign(&relay2);
    assert_eq!(
        verify_chain(&query, &[g0.clone(), wrong_req], 200),
        Err(ChainError::WrongRequest { index: 1 })
    );

    // Wrong origin_query_digest on grant 0.
    let mut wrong_origin = g0.clone();
    wrong_origin.origin_query_digest[0] ^= 0xFF;
    wrong_origin.sign(&relay1);
    assert_eq!(
        verify_chain(&query, &[wrong_origin], 200),
        Err(ChainError::WrongOriginQuery { index: 0 })
    );

    // Broken parent_grant_digest on grant 1.
    let mut broken_link = g1.clone();
    broken_link.parent_grant_digest = Some([0xAA; 32]);
    broken_link.sign(&relay2);
    assert_eq!(
        verify_chain(&query, &[g0.clone(), broken_link], 200),
        Err(ChainError::BrokenLink { index: 1 })
    );

    // Relay not granted by previous hop (outsider signs grant 1).
    let ungranted = RelayGrant::issue(&outsider, &query, Some(&g0), peer_key(13), 800);
    assert_eq!(
        verify_chain(&query, &[g0.clone(), ungranted], 200),
        Err(ChainError::RelayNotGranted { index: 1 })
    );

    // Tampered hop_index on grant 0.
    let mut bad_hop = g0.clone();
    bad_hop.hop_index = 2;
    bad_hop.sign(&relay1);
    assert_eq!(
        verify_chain(&query, &[bad_hop], 200),
        Err(ChainError::HopIndex { index: 0 })
    );

    // Tampered path on grant 1.
    let mut bad_path = g1.clone();
    bad_path.path = vec![peer_key(14), peer_key(12)];
    bad_path.sign(&relay2);
    assert_eq!(
        verify_chain(&query, &[g0.clone(), bad_path], 200),
        Err(ChainError::PathMismatch { index: 1 })
    );

    // Exceeding initial_max_hops (3) at hop_index 3 fails closed.
    let g2 = RelayGrant::issue(&responder, &query, Some(&g1), peer_key(14), 700);
    assert_eq!(
        verify_chain(&query, &[g0.clone(), g1.clone(), g2], 200),
        Err(ChainError::HopBoundExceeded { index: 2 })
    );

    // Widening expires_at beyond parent grant fails closed.
    let widened = RelayGrant::issue(&relay2, &query, Some(&g0), peer_key(13), 901);
    assert_eq!(
        verify_chain(&query, &[g0.clone(), widened], 200),
        Err(ChainError::ExpiryWidened { index: 1 })
    );

    // Replaying at grant 1 expiry boundary fails closed.
    assert_eq!(
        verify_chain(&query, &[g0.clone(), g1.clone()], 800),
        Err(ChainError::Expired { index: 1 })
    );

    // Single-bit signature tamper on grant 0 fails closed.
    let mut bad_sig = g0;
    bad_sig.signature[63] ^= 0x01;
    assert_eq!(
        verify_chain(&query, &[bad_sig], 200),
        Err(ChainError::BadSignature { index: 0 })
    );
}

#[test]
fn offline_replay_verify_response_enforces_end_to_end_provenance_and_receipts() {
    let origin = signing_key(20);
    let relay1 = signing_key(21);
    let relay2 = signing_key(22);
    let responder = signing_key(23);
    let imposter = signing_key(24);

    let query = OriginQuery::sign(&origin, [0x40; 32], sample_binding(100, 1_000, 3));

    // Direct response without relays succeeds when signed by the asked peer.
    let direct_resp = signed_response_for(
        &query,
        &responder,
        query.binding.scope.clone(),
        vec![b"item-direct".to_vec()],
    );
    let direct_verified = verify_response(
        &query,
        &peer_key(23),
        &RelayedResponse {
            response: direct_resp,
            grants: Vec::new(),
            receipts: Vec::new(),
        },
        300,
    )
    .unwrap();
    assert!(direct_verified.is_direct());
    assert_eq!(direct_verified.hop_count(), 0);
    assert_eq!(direct_verified.responder, peer_key(23));

    // Valid 2-hop relayed response succeeds.
    let g0 = RelayGrant::issue(&relay1, &query, None, peer_key(22), 900);
    let g1 = RelayGrant::issue(&relay2, &query, Some(&g0), peer_key(23), 800);
    let resp = signed_response_for(
        &query,
        &responder,
        query.binding.scope.clone(),
        vec![b"item-relayed".to_vec()],
    );
    let r0 = ForwardingReceipt::issue(&relay1, &g0, &resp, 260);
    let r1 = ForwardingReceipt::issue(&relay2, &g1, &resp, 255);
    let good = RelayedResponse {
        response: resp.clone(),
        grants: vec![g0.clone(), g1.clone()],
        receipts: vec![r0.clone(), r1.clone()],
    };
    let verified = verify_response(&query, &peer_key(21), &good, 300).unwrap();
    assert!(!verified.is_direct());
    assert_eq!(verified.hop_count(), 2);
    assert_eq!(verified.responder, peer_key(23));
    assert_eq!(verified.relays, vec![peer_key(21), peer_key(22)]);

    // First grant not signed by asked peer -> NotTheAskedPeer.
    assert_eq!(
        verify_response(&query, &peer_key(24), &good, 300),
        Err(ResponseError::NotTheAskedPeer)
    );

    // Imposter responder -> ResponderMismatch.
    let imposter_resp = signed_response_for(&query, &imposter, query.binding.scope.clone(), vec![]);
    let bad_responder = RelayedResponse {
        response: imposter_resp,
        grants: vec![g0.clone(), g1.clone()],
        receipts: vec![r0.clone(), r1.clone()],
    };
    assert_eq!(
        verify_response(&query, &peer_key(21), &bad_responder, 300),
        Err(ResponseError::ResponderMismatch)
    );

    // Tampered response payload after signing -> BadResponderSignature.
    let mut tampered_resp = resp;
    tampered_resp.results.push(b"injected".to_vec());
    let bad_resp_sig = RelayedResponse {
        response: tampered_resp,
        grants: vec![g0.clone(), g1.clone()],
        receipts: vec![r0.clone(), r1.clone()],
    };
    assert_eq!(
        verify_response(&query, &peer_key(21), &bad_resp_sig, 300),
        Err(ResponseError::BadResponderSignature)
    );

    // Missing receipt -> ReceiptCount.
    let missing_receipt = RelayedResponse {
        response: good.response.clone(),
        grants: vec![g0.clone(), g1.clone()],
        receipts: vec![r0.clone()],
    };
    assert_eq!(
        verify_response(&query, &peer_key(21), &missing_receipt, 300),
        Err(ResponseError::ReceiptCount)
    );

    // Swapped receipt order -> ReceiptMismatch at index 0.
    let swapped_receipts = RelayedResponse {
        response: good.response.clone(),
        grants: vec![g0.clone(), g1.clone()],
        receipts: vec![r1.clone(), r0.clone()],
    };
    assert_eq!(
        verify_response(&query, &peer_key(21), &swapped_receipts, 300),
        Err(ResponseError::ReceiptMismatch { index: 0 })
    );

    // Tampered receipt signature -> BadReceiptSignature at index 1.
    let mut bad_r1 = r1;
    bad_r1.signature[0] ^= 0x80;
    let bad_receipt_sig = RelayedResponse {
        response: good.response,
        grants: vec![g0, g1],
        receipts: vec![r0, bad_r1],
    };
    assert_eq!(
        verify_response(&query, &peer_key(21), &bad_receipt_sig, 300),
        Err(ResponseError::BadReceiptSignature { index: 1 })
    );
}
