#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::federation::slices::b17_query_grants` (#10249, #9144, #9110, #4406).

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, ORIGIN_QUERY_DOMAIN, OriginQuery,
    QueryError, RECEIPT_DOMAIN, RELAY_GRANT_DOMAIN, RESPONSE_DOMAIN, RelayGrant, RelayedResponse,
    ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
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
    fn prop_origin_query_hop_bound_and_expiry_boundaries(
        origin_seed in 1u8..50u8,
        nonce_byte in any::<u8>(),
        scope in prop::collection::vec(any::<u8>(), 1..24),
        issued_at in 100u64..10_000u64,
        ttl in 1u64..5_000u64,
        max_hops in 0u32..=(HOP_CEILING + 4),
    ) {
        let origin = signing_key(origin_seed);
        let expires_at = issued_at + ttl;
        let query = OriginQuery::sign(
            &origin,
            [nonce_byte; 32],
            make_binding([7u8; 32], scope, issued_at, expires_at, max_hops),
        );
        prop_assert!(query.preimage().starts_with(ORIGIN_QUERY_DOMAIN));

        if max_hops == 0 || max_hops > HOP_CEILING {
            prop_assert_eq!(query.verify(issued_at), Err(QueryError::HopBound));
            prop_assert_eq!(QueryError::HopBound.as_str(), "hop_bound");
        } else {
            prop_assert_eq!(query.verify(issued_at), Ok(()));
            prop_assert_eq!(query.verify(expires_at - 1), Ok(()));
            prop_assert_eq!(query.verify(expires_at), Err(QueryError::Expired));
            prop_assert_eq!(QueryError::Expired.as_str(), "expired");

            // Tampering request_id must fail with RequestIdMismatch.
            let mut bad_id = query.clone();
            bad_id.request_id.0[0] ^= 0xFF;
            prop_assert_eq!(bad_id.verify(issued_at), Err(QueryError::RequestIdMismatch));
            prop_assert_eq!(QueryError::RequestIdMismatch.as_str(), "request_id_mismatch");

            // Tampering signature must fail with BadSignature.
            let mut bad_sig = query.clone();
            bad_sig.signature[0] ^= 0x01;
            prop_assert_eq!(bad_sig.verify(issued_at), Err(QueryError::BadSignature));
            prop_assert_eq!(QueryError::BadSignature.as_str(), "bad_signature");
        }
    }

    #[test]
    fn prop_valid_multi_hop_chain_and_remaining_hops(
        origin_seed in 1u8..20u8,
        max_hops in 1u32..=HOP_CEILING,
        depth_frac in 0usize..=8usize,
        issued_at in 100u64..2_000u64,
        ttl in 200u64..2_000u64,
    ) {
        let origin = signing_key(origin_seed);
        let expires_at = issued_at + ttl;
        let query = OriginQuery::sign(
            &origin,
            [origin_seed.wrapping_add(3); 32],
            make_binding([9u8; 32], b"world:sync".to_vec(), issued_at, expires_at, max_hops),
        );

        let chain_len = depth_frac % usize::try_from(max_hops).unwrap();
        let mut grants: Vec<RelayGrant> = Vec::with_capacity(chain_len);
        let mut cur_expiry = expires_at;
        let mut relay_keys = Vec::new();
        for hop in 0..chain_len {
            let relay_key = signing_key(50 + u8::try_from(hop).unwrap());
            let child_key = signing_key(51 + u8::try_from(hop).unwrap());
            cur_expiry -= 1;
            let grant = RelayGrant::issue(
                &relay_key,
                &query,
                grants.last(),
                child_key.verifying_key().to_bytes(),
                cur_expiry,
            );
            prop_assert!(grant.preimage().starts_with(RELAY_GRANT_DOMAIN));
            relay_keys.push(relay_key.verifying_key().to_bytes());
            grants.push(grant);
        }

        let path = verify_chain(&query, &grants, issued_at).unwrap();
        prop_assert_eq!(path.depth(), chain_len);
        prop_assert_eq!(&path.relays, &relay_keys);
        let expected_rem = max_hops - (u32::try_from(chain_len).unwrap() + 1);
        prop_assert_eq!(path.remaining_hops, expected_rem);
        prop_assert_eq!(path.can_forward(), expected_rem > 0);
        for rk in &path.relays {
            prop_assert!(path.visits(rk));
        }
    }

    #[test]
    fn prop_chain_rejects_hop_bound_exceeded_and_expiry_widening(
        max_hops in 1u32..=4u32,
        widen_by in 1u64..100u64,
    ) {
        let origin = signing_key(1);
        let query = OriginQuery::sign(
            &origin,
            [2u8; 32],
            make_binding([3u8; 32], b"scope".to_vec(), 100, 1_000, max_hops),
        );

        // Build exactly max_hops grants -> last grant has hop_index == max_hops -> HopBoundExceeded.
        let mut grants: Vec<RelayGrant> = Vec::new();
        for hop in 0..usize::try_from(max_hops).unwrap() {
            let relay = signing_key(20 + u8::try_from(hop).unwrap());
            let child = signing_key(21 + u8::try_from(hop).unwrap());
            let g = RelayGrant::issue(
                &relay,
                &query,
                grants.last(),
                child.verifying_key().to_bytes(),
                900 - u64::try_from(hop).unwrap(),
            );
            grants.push(g);
        }
        let offending = usize::try_from(max_hops).unwrap() - 1;
        let err = verify_chain(&query, &grants, 200).unwrap_err();
        prop_assert_eq!(err, ChainError::HopBoundExceeded { index: offending });
        prop_assert_eq!(err.grant_index(), Some(offending));
        prop_assert_eq!(err.as_str(), "hop_bound_exceeded");

        // Widening expiry on hop 0 beyond query.binding.expires_at -> ExpiryWidened.
        // Production checks the hop bound before expiry widening
        // (b17_query_grants.rs:443-449: hop_index >= max_hops fires first),
        // so a lone grant only reaches the widening check when
        // max_hops >= 2 — the same guard the Expired scenario below uses,
        // and the shape of production's own widening test (max_hops = 3).
        let relay0 = signing_key(30);
        let child0 = signing_key(31);
        if max_hops >= 2 {
            let widened = RelayGrant::issue(
                &relay0,
                &query,
                None,
                child0.verifying_key().to_bytes(),
                1_000 + widen_by,
            );
            let err_widen = verify_chain(&query, &[widened], 200).unwrap_err();
            prop_assert_eq!(err_widen, ChainError::ExpiryWidened { index: 0 });
            prop_assert_eq!(err_widen.as_str(), "expiry_widened");
        }

        // Grant expired while query is still valid -> Expired.
        if max_hops >= 2 {
            let short = RelayGrant::issue(
                &relay0,
                &query,
                None,
                child0.verifying_key().to_bytes(),
                300,
            );
            let err_exp = verify_chain(&query, &[short], 300).unwrap_err();
            prop_assert_eq!(err_exp, ChainError::Expired { index: 0 });
            prop_assert_eq!(err_exp.as_str(), "expired");
        }
    }

    #[test]
    fn prop_chain_rejects_broken_link_ungranted_relay_and_tampered_sig(
        flip_byte in 1u8..=255u8,
    ) {
        let origin = signing_key(1);
        let r0 = signing_key(10);
        let r1 = signing_key(11);
        let imposter = signing_key(12);
        let leaf = signing_key(13);

        let query = OriginQuery::sign(
            &origin,
            [5u8; 32],
            make_binding([6u8; 32], b"scope".to_vec(), 100, 1_000, 4),
        );
        let g0 = RelayGrant::issue(&r0, &query, None, r1.verifying_key().to_bytes(), 900);
        let g1 = RelayGrant::issue(&r1, &query, Some(&g0), leaf.verifying_key().to_bytes(), 800);

        // Broken parent_grant_digest at index 1.
        let mut broken = g1.clone();
        broken.parent_grant_digest = Some([flip_byte; 32]);
        broken.sign(&r1);
        let err_link = verify_chain(&query, &[g0.clone(), broken], 200).unwrap_err();
        prop_assert_eq!(err_link, ChainError::BrokenLink { index: 1 });
        prop_assert_eq!(err_link.as_str(), "broken_link");

        // Ungranted relay signs index 1.
        let ungranted = RelayGrant::issue(&imposter, &query, Some(&g0), leaf.verifying_key().to_bytes(), 800);
        let err_rel = verify_chain(&query, &[g0.clone(), ungranted], 200).unwrap_err();
        prop_assert_eq!(err_rel, ChainError::RelayNotGranted { index: 1 });
        prop_assert_eq!(err_rel.as_str(), "relay_not_granted");

        // Tampered signature on index 0.
        let mut bad_sig = g0;
        bad_sig.signature[0] ^= flip_byte;
        let err_sig = verify_chain(&query, &[bad_sig], 200).unwrap_err();
        prop_assert_eq!(err_sig, ChainError::BadSignature { index: 0 });
        prop_assert_eq!(err_sig.as_str(), "bad_signature");
    }

    #[test]
    fn prop_direct_and_relayed_response_end_to_end_verification(
        scope in prop::collection::vec(any::<u8>(), 1..20),
        results in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..16), 0..4),
        completeness in completeness_strategy(),
        hop_count in 0usize..=3usize,
    ) {
        let origin = signing_key(1);
        let query = OriginQuery::sign(
            &origin,
            [4u8; 32],
            make_binding([8u8; 32], scope.clone(), 100, 1_000, 5),
        );

        let mut relay_keys: Vec<SigningKey> = (0..hop_count)
            .map(|i| signing_key(40 + u8::try_from(i).unwrap()))
            .collect();
        let responder_key = signing_key(99);
        let responder_id = responder_key.verifying_key().to_bytes();

        let mut grants: Vec<RelayGrant> = Vec::with_capacity(hop_count);
        for i in 0..hop_count {
            let child = if i + 1 < hop_count {
                relay_keys[i + 1].verifying_key().to_bytes()
            } else {
                responder_id
            };
            let g = RelayGrant::issue(
                &relay_keys[i],
                &query,
                grants.last(),
                child,
                900 - u64::try_from(i).unwrap() * 10,
            );
            grants.push(g);
        }

        let mut response = SignedResponse {
            request_id: query.request_id,
            responder_id,
            scope,
            policy_digest: [11u8; 32],
            completeness,
            results,
            generated_at: 250,
            signature: [0u8; 64],
        };
        response.sign(&responder_key);
        prop_assert!(response.preimage().starts_with(RESPONSE_DOMAIN));
        prop_assert_eq!(
            completeness.is_complete(),
            matches!(completeness, Completeness::Complete)
        );
        prop_assert!(!completeness.as_str().is_empty());

        let receipts: Vec<ForwardingReceipt> = relay_keys
            .iter_mut()
            .zip(&grants)
            .enumerate()
            .map(|(i, (rk, g))| {
                let r = ForwardingReceipt::issue(rk, g, &response, 260 + u64::try_from(i).unwrap());
                assert!(r.preimage().starts_with(RECEIPT_DOMAIN));
                r
            })
            .collect();

        let asked = grants.first().map_or(responder_id, |g| g.relay_id);
        let expected_digest = response.digest();
        let relayed = RelayedResponse {
            response,
            grants,
            receipts,
        };

        let verified = verify_response(&query, &asked, &relayed, 300).unwrap();
        prop_assert_eq!(verified.responder, responder_id);
        prop_assert_eq!(verified.hop_count(), hop_count);
        prop_assert_eq!(verified.is_direct(), hop_count == 0);
        prop_assert_eq!(verified.response_digest, expected_digest);
    }

    #[test]
    fn prop_relayed_response_rejects_imposter_scope_and_receipt_tampering(
        flip in 1u8..=255u8,
    ) {
        let origin = signing_key(1);
        let relay = signing_key(2);
        let responder = signing_key(3);
        let other = signing_key(4);

        let query = OriginQuery::sign(
            &origin,
            [9u8; 32],
            make_binding([10u8; 32], b"world:ok".to_vec(), 100, 1_000, 3),
        );
        let grant = RelayGrant::issue(&relay, &query, None, responder.verifying_key().to_bytes(), 900);
        let mut resp = SignedResponse {
            request_id: query.request_id,
            responder_id: responder.verifying_key().to_bytes(),
            scope: b"world:ok".to_vec(),
            policy_digest: [12u8; 32],
            completeness: Completeness::Partial,
            results: vec![b"row".to_vec()],
            generated_at: 200,
            signature: [0u8; 64],
        };
        resp.sign(&responder);
        let receipt = ForwardingReceipt::issue(&relay, &grant, &resp, 210);
        let base = RelayedResponse {
            response: resp,
            grants: vec![grant],
            receipts: vec![receipt],
        };

        // Asked a different peer than grants[0].relay_id -> NotTheAskedPeer.
        prop_assert_eq!(
            verify_response(&query, &other.verifying_key().to_bytes(), &base, 300),
            Err(ResponseError::NotTheAskedPeer)
        );

        // Missing receipt -> ReceiptCount.
        let mut missing_receipt = base.clone();
        missing_receipt.receipts.clear();
        prop_assert_eq!(
            verify_response(&query, &relay.verifying_key().to_bytes(), &missing_receipt, 300),
            Err(ResponseError::ReceiptCount)
        );

        // Tampered receipt response_digest -> ReceiptMismatch.
        let mut bad_receipt = base.clone();
        bad_receipt.receipts[0].response_digest[0] ^= flip;
        prop_assert_eq!(
            verify_response(&query, &relay.verifying_key().to_bytes(), &bad_receipt, 300),
            Err(ResponseError::ReceiptMismatch { index: 0 })
        );

        // Tampered receipt signature -> BadReceiptSignature.
        let mut bad_rcpt_sig = base.clone();
        bad_rcpt_sig.receipts[0].signature[0] ^= flip;
        prop_assert_eq!(
            verify_response(&query, &relay.verifying_key().to_bytes(), &bad_rcpt_sig, 300),
            Err(ResponseError::BadReceiptSignature { index: 0 })
        );

        // Tampered responder signature -> BadResponderSignature.
        let mut bad_resp_sig = base;
        bad_resp_sig.response.signature[0] ^= flip;
        prop_assert_eq!(
            verify_response(&query, &relay.verifying_key().to_bytes(), &bad_resp_sig, 300),
            Err(ResponseError::BadResponderSignature)
        );
    }
}
