//! Property-based tests for `id_sync::federation::slices::b17_query_grants` (Run 157, Refs #10249).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, OriginQuery, QueryError, RelayGrant,
    RelayedResponse, ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use proptest::prelude::*;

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
    span: u64,
    initial_max_hops: u32,
) -> QueryBinding {
    QueryBinding {
        query_digest,
        scope,
        issued_at,
        expires_at: issued_at.saturating_add(span),
        initial_max_hops,
    }
}

fn make_signed_response(
    responder_key: &SigningKey,
    query: &OriginQuery,
    policy_digest: [u8; 32],
    completeness: Completeness,
    results: Vec<Vec<u8>>,
    generated_at: u64,
) -> SignedResponse {
    let mut resp = SignedResponse {
        request_id: query.request_id,
        responder_id: responder_key.verifying_key().to_bytes(),
        scope: query.binding.scope.clone(),
        policy_digest,
        completeness,
        results,
        generated_at,
        signature: [0; 64],
    };
    resp.sign(responder_key);
    resp
}

proptest! {
    #[test]
    fn prop_origin_query_verify_respects_hops_window_and_tampering(
        origin_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        q_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..32),
        issued_at in 100u64..100_000u64,
        span in 1u64..10_000u64,
        max_hops in 1u32..=HOP_CEILING,
        sig_idx in 0usize..64usize,
    ) {
        let key = SigningKey::from_bytes(&origin_seed);
        let binding = make_binding(q_digest, scope.clone(), issued_at, span, max_hops);
        let query = OriginQuery::sign(&key, nonce, binding);

        prop_assert_eq!(query.verify(issued_at), Ok(()));
        prop_assert_eq!(query.verify(issued_at + span - 1), Ok(()));
        prop_assert_eq!(query.verify(issued_at + span), Err(QueryError::Expired));

        let mut bad_id = query.clone();
        bad_id.request_id.0[0] ^= 0xff;
        prop_assert_eq!(bad_id.verify(issued_at), Err(QueryError::RequestIdMismatch));

        let mut bad_sig = query.clone();
        bad_sig.signature[sig_idx] ^= 0x01;
        prop_assert_eq!(bad_sig.verify(issued_at), Err(QueryError::BadSignature));

        let zero_hops = OriginQuery::sign(&key, nonce, make_binding(q_digest, scope.clone(), issued_at, span, 0));
        prop_assert_eq!(zero_hops.verify(issued_at), Err(QueryError::HopBound));

        let over_hops = OriginQuery::sign(&key, nonce, make_binding(q_digest, scope, issued_at, span, HOP_CEILING + 1));
        prop_assert_eq!(over_hops.verify(issued_at), Err(QueryError::HopBound));
    }

    #[test]
    fn prop_grant_chain_verifies_depth_remaining_hops_and_expiry_narrowing(
        origin_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        relay_seeds in prop::collection::vec(any::<[u8; 32]>(), 1..=4),
        responder_seed in any::<[u8; 32]>(),
        extra_hops in 1u32..=4u32,
        now in 1_000u64..10_000u64,
    ) {
        let k = relay_seeds.len() as u32;
        let max_hops = (k + extra_hops).min(HOP_CEILING);
        prop_assume!(k < max_hops);

        let origin_key = SigningKey::from_bytes(&origin_seed);
        let responder_key = SigningKey::from_bytes(&responder_seed);
        let relay_keys: Vec<SigningKey> = relay_seeds.iter().map(SigningKey::from_bytes).collect();

        let expires_at = now + 1_000;
        let query = OriginQuery::sign(
            &origin_key,
            nonce,
            make_binding([9u8; 32], b"scope:test".to_vec(), now, 1_000, max_hops),
        );

        let mut grants: Vec<RelayGrant> = Vec::with_capacity(relay_keys.len());
        for i in 0..relay_keys.len() {
            let child = if i + 1 < relay_keys.len() {
                relay_keys[i + 1].verifying_key().to_bytes()
            } else {
                responder_key.verifying_key().to_bytes()
            };
            let grant_exp = expires_at - (i as u64) * 10;
            let parent = grants.last();
            grants.push(RelayGrant::issue(&relay_keys[i], &query, parent, child, grant_exp));
        }

        let path = verify_chain(&query, &grants, now).unwrap();
        prop_assert_eq!(path.depth(), relay_keys.len());
        prop_assert_eq!(path.holder, Some(responder_key.verifying_key().to_bytes()));
        prop_assert_eq!(path.remaining_hops, max_hops - (k + 1));
        prop_assert_eq!(path.can_forward(), path.remaining_hops > 0);
        for rk in &relay_keys {
            prop_assert!(path.visits(&rk.verifying_key().to_bytes()));
        }

        // Widening expiry on the first grant must be rejected
        let mut widened = grants.clone();
        widened[0].expires_at = expires_at + 1;
        widened[0].sign(&relay_keys[0]);
        let err = verify_chain(&query, &widened, now).unwrap_err();
        prop_assert_eq!(err, ChainError::ExpiryWidened { index: 0 });
        prop_assert_eq!(err.grant_index(), Some(0));
    }

    #[test]
    fn prop_grant_chain_rejects_broken_link_wrong_relay_and_bad_sig(
        origin_seed in any::<[u8; 32]>(),
        r1_seed in any::<[u8; 32]>(),
        r2_seed in any::<[u8; 32]>(),
        rogue_seed in any::<[u8; 32]>(),
        resp_seed in any::<[u8; 32]>(),
        sig_idx in 0usize..64usize,
    ) {
        prop_assume!(r2_seed != rogue_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let r1 = SigningKey::from_bytes(&r1_seed);
        let r2 = SigningKey::from_bytes(&r2_seed);
        let rogue = SigningKey::from_bytes(&rogue_seed);
        let resp = SigningKey::from_bytes(&resp_seed);

        let query = OriginQuery::sign(
            &origin_key,
            [1u8; 32],
            make_binding([2u8; 32], b"s".to_vec(), 100, 500, 4),
        );
        let g1 = RelayGrant::issue(&r1, &query, None, r2.verifying_key().to_bytes(), 500);
        let g2 = RelayGrant::issue(&r2, &query, Some(&g1), resp.verifying_key().to_bytes(), 450);

        let mut broken = g2.clone();
        broken.parent_grant_digest = Some([0xaa; 32]);
        broken.sign(&r2);
        prop_assert_eq!(
            verify_chain(&query, &[g1.clone(), broken], 200),
            Err(ChainError::BrokenLink { index: 1 })
        );

        let ungranted = RelayGrant::issue(&rogue, &query, Some(&g1), resp.verifying_key().to_bytes(), 450);
        prop_assert_eq!(
            verify_chain(&query, &[g1.clone(), ungranted], 200),
            Err(ChainError::RelayNotGranted { index: 1 })
        );

        let mut bad_sig = g2;
        bad_sig.signature[sig_idx] ^= 0xff;
        prop_assert_eq!(
            verify_chain(&query, &[g1, bad_sig], 200),
            Err(ChainError::BadSignature { index: 1 })
        );
    }

    #[test]
    fn prop_direct_and_relayed_response_verify_and_detect_tampering(
        origin_seed in any::<[u8; 32]>(),
        r1_seed in any::<[u8; 32]>(),
        r2_seed in any::<[u8; 32]>(),
        resp_seed in any::<[u8; 32]>(),
        imposter_seed in any::<[u8; 32]>(),
        completeness in arb_completeness(),
        payload in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        prop_assume!(r1_seed != imposter_seed && resp_seed != imposter_seed);
        let origin = SigningKey::from_bytes(&origin_seed);
        let r1 = SigningKey::from_bytes(&r1_seed);
        let r2 = SigningKey::from_bytes(&r2_seed);
        let resp = SigningKey::from_bytes(&resp_seed);
        let imposter = SigningKey::from_bytes(&imposter_seed);

        let query = OriginQuery::sign(
            &origin,
            [3u8; 32],
            make_binding([4u8; 32], b"world:beta".to_vec(), 100, 1_000, 4),
        );
        let signed_resp = make_signed_response(
            &resp,
            &query,
            [5u8; 32],
            completeness,
            vec![payload],
            200,
        );

        // Direct response
        let direct = RelayedResponse {
            response: signed_resp.clone(),
            grants: Vec::new(),
            receipts: Vec::new(),
        };
        let verified_direct =
            verify_response(&query, &resp.verifying_key().to_bytes(), &direct, 250).unwrap();
        prop_assert!(verified_direct.is_direct());
        prop_assert_eq!(verified_direct.hop_count(), 0);

        // 2-hop relayed response
        let g1 = RelayGrant::issue(&r1, &query, None, r2.verifying_key().to_bytes(), 900);
        let g2 = RelayGrant::issue(&r2, &query, Some(&g1), resp.verifying_key().to_bytes(), 800);
        let rc1 = ForwardingReceipt::issue(&r1, &g1, &signed_resp, 210);
        let rc2 = ForwardingReceipt::issue(&r2, &g2, &signed_resp, 220);

        let relayed = RelayedResponse {
            response: signed_resp.clone(),
            grants: vec![g1.clone(), g2.clone()],
            receipts: vec![rc1.clone(), rc2.clone()],
        };
        let verified =
            verify_response(&query, &r1.verifying_key().to_bytes(), &relayed, 250).unwrap();
        prop_assert!(!verified.is_direct());
        prop_assert_eq!(verified.hop_count(), 2);
        prop_assert_eq!(verified.responder, resp.verifying_key().to_bytes());
        prop_assert_eq!(verified.response_digest, signed_resp.digest());

        // Wrong asked peer
        prop_assert_eq!(
            verify_response(&query, &imposter.verifying_key().to_bytes(), &relayed, 250),
            Err(ResponseError::NotTheAskedPeer)
        );

        // Missing receipt
        let missing_rc = RelayedResponse {
            response: signed_resp.clone(),
            grants: vec![g1.clone(), g2.clone()],
            receipts: vec![rc1.clone()],
        };
        prop_assert_eq!(
            verify_response(&query, &r1.verifying_key().to_bytes(), &missing_rc, 250),
            Err(ResponseError::ReceiptCount)
        );

        // Tampered receipt signature
        let mut bad_rc2 = rc2;
        bad_rc2.signature[0] ^= 0xff;
        let bad_rc_relayed = RelayedResponse {
            response: signed_resp,
            grants: vec![g1, g2],
            receipts: vec![rc1, bad_rc2],
        };
        prop_assert_eq!(
            verify_response(&query, &r1.verifying_key().to_bytes(), &bad_rc_relayed, 250),
            Err(ResponseError::BadReceiptSignature { index: 1 })
        );
    }
}
