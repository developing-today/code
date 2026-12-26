//! Property-based tests for `federation::slices::b17_query_grants` (#10249).
//!
//! Covers origin query signing/verification boundaries, relay grant chain
//! invariants (depth, hop bounds, monotonic expiry narrowing, link/signer
//! integrity), and direct vs. relayed response provenance verification.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, OriginQuery, QueryError, RelayGrant,
    RelayedResponse, ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_scope() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..=48)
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
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn origin_query_verify_respects_hop_bound_and_expiry_boundaries(
        origin_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        query_digest in arb_bytes32(),
        scope in arb_scope(),
        issued_at in 0u64..10_000,
        expires_at in 0u64..10_000,
        now in 0u64..10_000,
        initial_max_hops in 0u32..=16,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let binding = make_binding(query_digest, scope, issued_at, expires_at, initial_max_hops);
        let query = OriginQuery::sign(&origin_key, nonce, binding);

        let verdict = query.verify(now);
        if initial_max_hops == 0 || initial_max_hops > HOP_CEILING {
            prop_assert_eq!(verdict, Err(QueryError::HopBound));
            prop_assert_eq!(QueryError::HopBound.as_str(), "hop_bound");
        } else if expires_at <= issued_at || now >= expires_at {
            prop_assert_eq!(verdict, Err(QueryError::Expired));
            prop_assert_eq!(QueryError::Expired.as_str(), "expired");
        } else {
            prop_assert_eq!(verdict, Ok(()));
        }
    }

    #[test]
    fn origin_query_rejects_tampered_request_id_and_signature(
        origin_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        query_digest in arb_bytes32(),
        scope in arb_scope(),
        flip_byte in 0usize..32,
        sig_byte in 0usize..64,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let binding = make_binding(query_digest, scope, 100, 1_000, 3);
        let query = OriginQuery::sign(&origin_key, nonce, binding);
        prop_assert_eq!(query.verify(500), Ok(()));

        let mut bad_id = query.clone();
        bad_id.request_id.0[flip_byte] ^= 0x01;
        prop_assert_eq!(bad_id.verify(500), Err(QueryError::RequestIdMismatch));
        prop_assert_eq!(QueryError::RequestIdMismatch.as_str(), "request_id_mismatch");

        let mut bad_sig = query;
        bad_sig.signature[sig_byte] ^= 0x80;
        prop_assert_eq!(bad_sig.verify(500), Err(QueryError::BadSignature));
        prop_assert_eq!(QueryError::BadSignature.as_str(), "bad_signature");
    }

    #[test]
    fn valid_relay_chain_verifies_depth_holder_and_remaining_hops(
        origin_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        query_digest in arb_bytes32(),
        scope in arb_scope(),
        max_hops in 1u32..=HOP_CEILING,
        chain_len in 0usize..=4,
        relay_seeds in prop::collection::vec(arb_bytes32(), 5),
        responder_seed in arb_bytes32(),
        deltas in prop::collection::vec(0u64..=50, 4),
    ) {
        let actual_len = chain_len.min((max_hops - 1) as usize);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let base_expiry = 1_000u64;
        let query = OriginQuery::sign(
            &origin_key,
            nonce,
            make_binding(query_digest, scope, 100, base_expiry, max_hops),
        );

        let relay_keys: Vec<SigningKey> = relay_seeds.iter().map(SigningKey::from_bytes).collect();
        let responder_key = SigningKey::from_bytes(&responder_seed);

        let mut grants = Vec::with_capacity(actual_len);
        let mut current_expiry = base_expiry;
        for idx in 0..actual_len {
            current_expiry = current_expiry.saturating_sub(deltas[idx]).max(500);
            let child = if idx + 1 < actual_len {
                relay_keys[idx + 1].verifying_key().to_bytes()
            } else {
                responder_key.verifying_key().to_bytes()
            };
            let parent = grants.last();
            grants.push(RelayGrant::issue(
                &relay_keys[idx],
                &query,
                parent,
                child,
                current_expiry,
            ));
        }

        let path = verify_chain(&query, &grants, 499).expect("valid chain must verify");
        prop_assert_eq!(path.depth(), actual_len);
        prop_assert_eq!(
            path.remaining_hops,
            max_hops.saturating_sub((actual_len as u32).saturating_add(1))
        );
        prop_assert_eq!(path.can_forward(), path.remaining_hops > 0);
        for relay in &relay_keys[..actual_len] {
            let pk = relay.verifying_key().to_bytes();
            prop_assert!(path.visits(&pk));
        }
        if actual_len == 0 {
            prop_assert_eq!(path.holder, None);
        } else {
            prop_assert_eq!(path.holder, Some(responder_key.verifying_key().to_bytes()));
        }
    }

    #[test]
    fn relay_chain_rejects_hop_bound_and_expiry_widening(
        origin_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        relay1_seed in arb_bytes32(),
        relay2_seed in arb_bytes32(),
        responder_seed in arb_bytes32(),
        widen_by in 1u64..=500,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay1 = SigningKey::from_bytes(&relay1_seed);
        let relay2 = SigningKey::from_bytes(&relay2_seed);
        let responder = SigningKey::from_bytes(&responder_seed);

        let query_1hop = OriginQuery::sign(
            &origin_key,
            nonce,
            make_binding([1u8; 32], b"scope:a".to_vec(), 100, 1_000, 1),
        );
        let over_hop = RelayGrant::issue(
            &relay1,
            &query_1hop,
            None,
            responder.verifying_key().to_bytes(),
            900,
        );
        let hop_err = verify_chain(&query_1hop, &[over_hop], 200).unwrap_err();
        prop_assert_eq!(hop_err, ChainError::HopBoundExceeded { index: 0 });
        prop_assert_eq!(hop_err.grant_index(), Some(0));
        prop_assert_eq!(hop_err.as_str(), "hop_bound_exceeded");

        let query_3hop = OriginQuery::sign(
            &origin_key,
            nonce,
            make_binding([2u8; 32], b"scope:b".to_vec(), 100, 1_000, 3),
        );
        let g0 = RelayGrant::issue(
            &relay1,
            &query_3hop,
            None,
            relay2.verifying_key().to_bytes(),
            800,
        );
        let g1_widened = RelayGrant::issue(
            &relay2,
            &query_3hop,
            Some(&g0),
            responder.verifying_key().to_bytes(),
            800u64.saturating_add(widen_by),
        );
        let wide_err = verify_chain(&query_3hop, &[g0, g1_widened], 200).unwrap_err();
        prop_assert_eq!(wide_err, ChainError::ExpiryWidened { index: 1 });
        prop_assert_eq!(wide_err.grant_index(), Some(1));
        prop_assert_eq!(wide_err.as_str(), "expiry_widened");
    }

    #[test]
    fn relay_chain_rejects_broken_link_wrong_relay_and_bad_signature(
        origin_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        relay1_seed in arb_bytes32(),
        relay2_seed in arb_bytes32(),
        imposter_seed in arb_bytes32(),
        responder_seed in arb_bytes32(),
        sig_byte in 0usize..64,
    ) {
        prop_assume!(relay2_seed != imposter_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay1 = SigningKey::from_bytes(&relay1_seed);
        let relay2 = SigningKey::from_bytes(&relay2_seed);
        let imposter = SigningKey::from_bytes(&imposter_seed);
        let responder = SigningKey::from_bytes(&responder_seed);

        let query = OriginQuery::sign(
            &origin_key,
            nonce,
            make_binding([3u8; 32], b"scope:c".to_vec(), 100, 1_000, 4),
        );
        let g0 = RelayGrant::issue(
            &relay1,
            &query,
            None,
            relay2.verifying_key().to_bytes(),
            900,
        );
        let g1 = RelayGrant::issue(
            &relay2,
            &query,
            Some(&g0),
            responder.verifying_key().to_bytes(),
            850,
        );

        let mut broken = g1.clone();
        broken.parent_grant_digest = Some([0xAAu8; 32]);
        broken.sign(&relay2);
        prop_assert_eq!(
            verify_chain(&query, &[g0.clone(), broken], 200),
            Err(ChainError::BrokenLink { index: 1 })
        );

        let ungranted = RelayGrant::issue(
            &imposter,
            &query,
            Some(&g0),
            responder.verifying_key().to_bytes(),
            850,
        );
        prop_assert_eq!(
            verify_chain(&query, &[g0.clone(), ungranted], 200),
            Err(ChainError::RelayNotGranted { index: 1 })
        );

        let mut bad_sig = g1;
        bad_sig.signature[sig_byte] ^= 0x01;
        prop_assert_eq!(
            verify_chain(&query, &[g0, bad_sig], 200),
            Err(ChainError::BadSignature { index: 1 })
        );
    }

    #[test]
    fn verify_response_direct_and_relayed_roundtrip_and_tamper_rejection(
        origin_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        query_digest in arb_bytes32(),
        scope in arb_scope(),
        policy_digest in arb_bytes32(),
        completeness in arb_completeness(),
        results in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=24), 0..=3),
        hop_count in 0usize..=3,
        relay_seeds in prop::collection::vec(arb_bytes32(), 3),
        responder_seed in arb_bytes32(),
        other_seed in arb_bytes32(),
    ) {
        prop_assume!(other_seed != relay_seeds[0]);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_keys: Vec<SigningKey> = relay_seeds.iter().map(SigningKey::from_bytes).collect();
        let responder = SigningKey::from_bytes(&responder_seed);
        let other = SigningKey::from_bytes(&other_seed);

        let query = OriginQuery::sign(
            &origin_key,
            nonce,
            make_binding(query_digest, scope.clone(), 100, 1_000, HOP_CEILING),
        );

        let mut response = SignedResponse {
            request_id: query.request_id,
            responder_id: responder.verifying_key().to_bytes(),
            scope: scope.clone(),
            policy_digest,
            completeness,
            results,
            generated_at: 250,
            signature: [0u8; 64],
        };
        response.sign(&responder);

        let mut grants = Vec::with_capacity(hop_count);
        let mut receipts = Vec::with_capacity(hop_count);
        for idx in 0..hop_count {
            let child = if idx + 1 < hop_count {
                relay_keys[idx + 1].verifying_key().to_bytes()
            } else {
                responder.verifying_key().to_bytes()
            };
            let grant = RelayGrant::issue(
                &relay_keys[idx],
                &query,
                grants.last(),
                child,
                900 - (idx as u64) * 10,
            );
            let receipt = ForwardingReceipt::issue(&relay_keys[idx], &grant, &response, 260);
            grants.push(grant);
            receipts.push(receipt);
        }

        let asked = if hop_count == 0 {
            responder.verifying_key().to_bytes()
        } else {
            relay_keys[0].verifying_key().to_bytes()
        };

        let relayed = RelayedResponse {
            response: response.clone(),
            grants: grants.clone(),
            receipts: receipts.clone(),
        };

        let verified = verify_response(&query, &asked, &relayed, 300)
            .expect("valid direct or relayed response must verify");
        prop_assert_eq!(verified.responder, responder.verifying_key().to_bytes());
        prop_assert_eq!(verified.is_direct(), hop_count == 0);
        prop_assert_eq!(verified.hop_count(), hop_count);
        prop_assert_eq!(verified.response_digest, response.digest());
        prop_assert_eq!(completeness.is_complete(), matches!(completeness, Completeness::Complete));
        prop_assert!(!completeness.as_str().is_empty());

        let mut bad_sig = relayed.clone();
        bad_sig.response.signature[0] ^= 0xFF;
        prop_assert_eq!(
            verify_response(&query, &asked, &bad_sig, 300),
            Err(ResponseError::BadResponderSignature)
        );
        prop_assert_eq!(ResponseError::BadResponderSignature.as_str(), "bad_responder_signature");

        if hop_count > 0 {
            let wrong_asked = other.verifying_key().to_bytes();
            prop_assert_eq!(
                verify_response(&query, &wrong_asked, &relayed, 300),
                Err(ResponseError::NotTheAskedPeer)
            );

            let mut missing_receipt = relayed.clone();
            missing_receipt.receipts.pop();
            prop_assert_eq!(
                verify_response(&query, &asked, &missing_receipt, 300),
                Err(ResponseError::ReceiptCount)
            );

            let mut bad_receipt_sig = relayed;
            bad_receipt_sig.receipts[0].signature[0] ^= 0x01;
            prop_assert_eq!(
                verify_response(&query, &asked, &bad_receipt_sig, 300),
                Err(ResponseError::BadReceiptSignature { index: 0 })
            );
        }
    }
}
