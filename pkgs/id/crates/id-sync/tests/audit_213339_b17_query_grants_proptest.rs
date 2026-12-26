#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit suite for `id_sync::federation::slices::b17_query_grants`.
//!
//! Covers `OriginQuery` signing/verification/tamper rejection, multi-hop
//! `RelayGrant` chain invariants (`remaining_hops`, `depth`, `visits`, expiry
//! narrowing, broken links, hop-bound enforcement), and end-to-end
//! `verify_response` provenance for both direct and relayed responses.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, OriginQuery, QueryError, RelayGrant,
    RelayedResponse, ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::{QueryBinding, RequestId};
use proptest::prelude::*;

fn completeness_strategy() -> impl Strategy<Value = Completeness> {
    prop_oneof![
        Just(Completeness::Unstated),
        Just(Completeness::Partial),
        Just(Completeness::Complete),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn origin_query_sign_verify_and_tamper_detection(
        origin_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 0..=48),
        issued_at in 0u64..1_000_000_000u64,
        ttl in 1u64..100_000u64,
        max_hops in 1u32..=HOP_CEILING,
        sig_flip_idx in 0usize..64,
        sig_flip_mask in 1u8..=u8::MAX,
    ) {
        let key = SigningKey::from_bytes(&origin_seed);
        let expires_at = issued_at + ttl;
        let binding = QueryBinding {
            query_digest,
            scope,
            issued_at,
            expires_at,
            initial_max_hops: max_hops,
        };
        let query = OriginQuery::sign(&key, nonce, binding.clone());
        let expected_id = RequestId::derive(&query.origin, &nonce, &binding);
        prop_assert_eq!(query.request_id, expected_id);

        // Valid before expires_at; expired at and after expires_at.
        prop_assert_eq!(query.verify(issued_at), Ok(()));
        prop_assert_eq!(query.verify(expires_at - 1), Ok(()));
        prop_assert_eq!(query.verify(expires_at), Err(QueryError::Expired));

        // RequestId mismatch is detected first.
        let mut bad_id = query.clone();
        bad_id.request_id.0[0] ^= 0xFF;
        prop_assert_eq!(bad_id.verify(issued_at), Err(QueryError::RequestIdMismatch));

        // Signature tampering is rejected.
        let mut bad_sig = query.clone();
        bad_sig.signature[sig_flip_idx] ^= sig_flip_mask;
        prop_assert_eq!(bad_sig.verify(issued_at), Err(QueryError::BadSignature));

        // Hop bound 0 and HOP_CEILING + 1 are rejected.
        let mut zero_hops = binding.clone();
        zero_hops.initial_max_hops = 0;
        prop_assert_eq!(
            OriginQuery::sign(&key, nonce, zero_hops).verify(issued_at),
            Err(QueryError::HopBound)
        );
        let mut over_hops = binding.clone();
        over_hops.initial_max_hops = HOP_CEILING + 1;
        prop_assert_eq!(
            OriginQuery::sign(&key, nonce, over_hops).verify(issued_at),
            Err(QueryError::HopBound)
        );

        // Zero-duration window (expires_at == issued_at) is expired.
        let mut zero_span = binding;
        zero_span.expires_at = issued_at;
        prop_assert_eq!(
            OriginQuery::sign(&key, nonce, zero_span).verify(issued_at.saturating_sub(1)),
            Err(QueryError::Expired)
        );
    }

    #[test]
    fn verify_chain_multi_hop_conservation_and_hop_bound_enforcement(
        origin_seed in any::<[u8; 32]>(),
        relay_seeds in prop::collection::vec(any::<[u8; 32]>(), 9..=9),
        responder_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        max_hops in 1u32..=HOP_CEILING,
        depth_raw in 0usize..8,
        issued_at in 100u64..1_000_000u64,
    ) {
        let depth = depth_raw % (max_hops as usize);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let responder_key = SigningKey::from_bytes(&responder_seed);
        let relay_keys: Vec<SigningKey> = relay_seeds.iter().map(SigningKey::from_bytes).collect();

        let expires_at = issued_at + 1_000;
        let binding = QueryBinding {
            query_digest: [3u8; 32],
            scope: b"world:b17".to_vec(),
            issued_at,
            expires_at,
            initial_max_hops: max_hops,
        };
        let query = OriginQuery::sign(&origin_key, nonce, binding);

        let mut grants: Vec<RelayGrant> = Vec::with_capacity(depth);
        for i in 0..depth {
            let child = if i + 1 < depth {
                relay_keys[i + 1].verifying_key().to_bytes()
            } else {
                responder_key.verifying_key().to_bytes()
            };
            let grant_exp = expires_at - u64::try_from(i).unwrap();
            let g = RelayGrant::issue(&relay_keys[i], &query, grants.last(), child, grant_exp);
            grants.push(g);
        }

        let path = verify_chain(&query, &grants, issued_at).unwrap();
        prop_assert_eq!(path.depth(), depth);
        prop_assert_eq!(
            path.remaining_hops,
            max_hops - (u32::try_from(depth).unwrap() + 1)
        );
        prop_assert_eq!(path.can_forward(), path.remaining_hops > 0);
        prop_assert_eq!(path.holder, grants.last().map(|g| g.child_id));
        for g in &grants {
            prop_assert!(path.visits(&g.relay_id));
        }

        // Building a chain of length == max_hops must fail at index max_hops - 1 with HopBoundExceeded.
        let mut full_grants: Vec<RelayGrant> = Vec::with_capacity(max_hops as usize);
        for i in 0..(max_hops as usize) {
            let child = if i + 1 < (max_hops as usize) {
                relay_keys[i + 1].verifying_key().to_bytes()
            } else {
                responder_key.verifying_key().to_bytes()
            };
            let g = RelayGrant::issue(
                &relay_keys[i],
                &query,
                full_grants.last(),
                child,
                expires_at - u64::try_from(i).unwrap(),
            );
            full_grants.push(g);
        }
        let err = verify_chain(&query, &full_grants, issued_at).unwrap_err();
        prop_assert_eq!(
            err,
            ChainError::HopBoundExceeded {
                index: (max_hops as usize) - 1
            }
        );
        prop_assert_eq!(err.grant_index(), Some((max_hops as usize) - 1));
    }

    #[test]
    fn verify_chain_rejects_expiry_widening_broken_link_and_bad_signature(
        origin_seed in any::<[u8; 32]>(),
        r0_seed in any::<[u8; 32]>(),
        r1_seed in any::<[u8; 32]>(),
        resp_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        widen_by in 1u64..1000u64,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let r0 = SigningKey::from_bytes(&r0_seed);
        let r1 = SigningKey::from_bytes(&r1_seed);
        let resp = SigningKey::from_bytes(&resp_seed);

        let binding = QueryBinding {
            query_digest: [9u8; 32],
            scope: b"world:chain".to_vec(),
            issued_at: 100,
            expires_at: 1_000,
            initial_max_hops: 4,
        };
        let query = OriginQuery::sign(&origin_key, nonce, binding);
        let g0 = RelayGrant::issue(&r0, &query, None, r1.verifying_key().to_bytes(), 800);
        let g1 = RelayGrant::issue(&r1, &query, Some(&g0), resp.verifying_key().to_bytes(), 700);
        prop_assert!(verify_chain(&query, &[g0.clone(), g1.clone()], 200).is_ok());

        // Widening g1 expiry beyond g0.expires_at (800).
        let g1_wide = RelayGrant::issue(
            &r1,
            &query,
            Some(&g0),
            resp.verifying_key().to_bytes(),
            800 + widen_by,
        );
        prop_assert_eq!(
            verify_chain(&query, &[g0.clone(), g1_wide], 200),
            Err(ChainError::ExpiryWidened { index: 1 })
        );

        // Broken parent_grant_digest link on g1.
        let mut g1_broken = g1.clone();
        g1_broken.parent_grant_digest = Some([0xAAu8; 32]);
        g1_broken.sign(&r1);
        prop_assert_eq!(
            verify_chain(&query, &[g0.clone(), g1_broken], 200),
            Err(ChainError::BrokenLink { index: 1 })
        );

        // Tampered signature on g1.
        let mut g1_bad_sig = g1.clone();
        g1_bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(
            verify_chain(&query, &[g0.clone(), g1_bad_sig], 200),
            Err(ChainError::BadSignature { index: 1 })
        );

        // Expired at exact g1.expires_at boundary.
        prop_assert_eq!(
            verify_chain(&query, &[g0, g1], 700),
            Err(ChainError::Expired { index: 1 })
        );
    }

    #[test]
    fn verify_response_direct_and_relayed_provenance_invariants(
        origin_seed in any::<[u8; 32]>(),
        r0_seed in any::<[u8; 32]>(),
        r1_seed in any::<[u8; 32]>(),
        resp_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..=32),
        completeness in completeness_strategy(),
        results in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=24), 0..=4),
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let r0 = SigningKey::from_bytes(&r0_seed);
        let r1 = SigningKey::from_bytes(&r1_seed);
        let resp = SigningKey::from_bytes(&resp_seed);
        let other = SigningKey::from_bytes(&other_seed);

        let r0_id = r0.verifying_key().to_bytes();
        let r1_id = r1.verifying_key().to_bytes();
        let resp_id = resp.verifying_key().to_bytes();
        let other_id = other.verifying_key().to_bytes();

        let binding = QueryBinding {
            query_digest: [5u8; 32],
            scope: scope.clone(),
            issued_at: 100,
            expires_at: 1_000,
            initial_max_hops: 4,
        };
        let query = OriginQuery::sign(&origin_key, nonce, binding);

        let mut response = SignedResponse {
            request_id: query.request_id,
            responder_id: resp_id,
            scope,
            policy_digest: [7u8; 32],
            completeness,
            results,
            generated_at: 250,
            signature: [0u8; 64],
        };
        response.sign(&resp);

        // 1. Direct response verification.
        let direct = RelayedResponse {
            response: response.clone(),
            grants: Vec::new(),
            receipts: Vec::new(),
        };
        let vr_direct = verify_response(&query, &resp_id, &direct, 300).unwrap();
        prop_assert!(vr_direct.is_direct());
        prop_assert_eq!(vr_direct.hop_count(), 0);
        prop_assert_eq!(vr_direct.responder, resp_id);
        prop_assert_eq!(vr_direct.response_digest, response.digest());

        // 2. Two-hop relayed response verification.
        let g0 = RelayGrant::issue(&r0, &query, None, r1_id, 900);
        let g1 = RelayGrant::issue(&r1, &query, Some(&g0), resp_id, 800);
        let rec0 = ForwardingReceipt::issue(&r0, &g0, &response, 270);
        let rec1 = ForwardingReceipt::issue(&r1, &g1, &response, 260);
        let relayed = RelayedResponse {
            response: response.clone(),
            grants: vec![g0, g1],
            receipts: vec![rec0, rec1],
        };
        let vr_relayed = verify_response(&query, &r0_id, &relayed, 300).unwrap();
        prop_assert!(!vr_relayed.is_direct());
        prop_assert_eq!(vr_relayed.hop_count(), 2);
        prop_assert_eq!(vr_relayed.relays, vec![r0_id, r1_id]);
        prop_assert_eq!(vr_relayed.responder, resp_id);

        // Wrong asked peer is rejected when distinct from r0_id.
        if other_id != r0_id {
            prop_assert_eq!(
                verify_response(&query, &other_id, &relayed, 300),
                Err(ResponseError::NotTheAskedPeer)
            );
        }

        // Dropping a receipt yields ReceiptCount.
        let mut short_receipts = relayed.clone();
        short_receipts.receipts.pop();
        prop_assert_eq!(
            verify_response(&query, &r0_id, &short_receipts, 300),
            Err(ResponseError::ReceiptCount)
        );

        // Tampering receipt response_digest (re-signed) yields ReceiptMismatch.
        let mut bad_receipt = relayed.clone();
        bad_receipt.receipts[1].response_digest[0] ^= 0xFF;
        bad_receipt.receipts[1].sign(&r1);
        prop_assert_eq!(
            verify_response(&query, &r0_id, &bad_receipt, 300),
            Err(ResponseError::ReceiptMismatch { index: 1 })
        );

        // Flipping receipt signature yields BadReceiptSignature.
        let mut bad_rec_sig = relayed.clone();
        bad_rec_sig.receipts[0].signature[0] ^= 0x01;
        prop_assert_eq!(
            verify_response(&query, &r0_id, &bad_rec_sig, 300),
            Err(ResponseError::BadReceiptSignature { index: 0 })
        );

        // Flipping responder signature yields BadResponderSignature.
        let mut bad_resp_sig = relayed;
        bad_resp_sig.response.signature[0] ^= 0x01;
        prop_assert_eq!(
            verify_response(&query, &r0_id, &bad_resp_sig, 300),
            Err(ResponseError::BadResponderSignature)
        );
    }
}

#[test]
fn error_and_completeness_labels_are_stable() {
    assert_eq!(Completeness::Unstated.as_str(), "unstated");
    assert_eq!(Completeness::Partial.as_str(), "partial");
    assert_eq!(Completeness::Complete.as_str(), "complete");
    assert!(!Completeness::Unstated.is_complete());
    assert!(!Completeness::Partial.is_complete());
    assert!(Completeness::Complete.is_complete());

    assert_eq!(QueryError::Expired.as_str(), "expired");
    assert_eq!(ChainError::Query(QueryError::HopBound).grant_index(), None);
    assert_eq!(ChainError::BrokenLink { index: 2 }.as_str(), "broken_link");
    assert_eq!(ResponseError::ReceiptCount.as_str(), "receipt_count");
}
