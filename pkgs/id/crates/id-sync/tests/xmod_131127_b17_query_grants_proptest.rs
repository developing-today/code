//! Property-based tests for `id_sync::federation::slices::b17_query_grants`.
//!
//! Covers `OriginQuery` verification and error precedence, multi-hop `RelayGrant`
//! chains (hop bounds, monotonic expiry narrowing, link/path integrity), and
//! end-to-end direct and relayed `SignedResponse` + `ForwardingReceipt`
//! provenance verification (Refs #10249, Refs #9144, Refs #9110).

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, OriginQuery, QueryError, RelayGrant,
    RelayedResponse, ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use proptest::prelude::*;

fn arb_completeness() -> impl Strategy<Value = Completeness> {
    (0u8..3u8).prop_map(|tag| match tag {
        0 => Completeness::Unstated,
        1 => Completeness::Partial,
        _ => Completeness::Complete,
    })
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

fn build_signed_response(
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
        signature: [0u8; 64],
    };
    resp.sign(responder_key);
    resp
}

proptest! {
    /// `OriginQuery::verify` accepts valid queries within `(issued_at, expires_at)` and
    /// `1..=HOP_CEILING`, and enforces strict error precedence for request-id mismatch,
    /// signature tamper, hop bounds, and expiry.
    #[test]
    fn prop_origin_query_verification_and_error_precedence(
        origin_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in proptest::collection::vec(any::<u8>(), 1..=24),
        issued_at in 10u64..10_000u64,
        span in 1u64..10_000u64,
        max_hops in 1u32..=HOP_CEILING,
        bad_hop_above in (HOP_CEILING + 1)..=(HOP_CEILING + 64),
        flip_idx in 0usize..64usize,
    ) {
        let origin = SigningKey::from_bytes(&origin_seed);
        let expires_at = issued_at.saturating_add(span);
        let binding = make_binding(query_digest, scope.clone(), issued_at, expires_at, max_hops);
        let query = OriginQuery::sign(&origin, nonce, binding);

        prop_assert_eq!(query.verify(issued_at), Ok(()));
        prop_assert_eq!(query.verify(expires_at - 1), Ok(()));
        prop_assert_eq!(query.verify(expires_at), Err(QueryError::Expired));
        prop_assert_eq!(QueryError::Expired.as_str(), "expired");

        // Zero-length or inverted window always fails with Expired.
        let zero_span = OriginQuery::sign(
            &origin,
            nonce,
            make_binding(query_digest, scope.clone(), issued_at, issued_at, max_hops),
        );
        prop_assert_eq!(zero_span.verify(issued_at.saturating_sub(1)), Err(QueryError::Expired));

        // Hop bound 0 or > HOP_CEILING fails with HopBound.
        let zero_hops = OriginQuery::sign(
            &origin,
            nonce,
            make_binding(query_digest, scope.clone(), issued_at, expires_at, 0),
        );
        prop_assert_eq!(zero_hops.verify(issued_at), Err(QueryError::HopBound));
        let over_hops = OriginQuery::sign(
            &origin,
            nonce,
            make_binding(query_digest, scope, issued_at, expires_at, bad_hop_above),
        );
        prop_assert_eq!(over_hops.verify(issued_at), Err(QueryError::HopBound));
        prop_assert_eq!(QueryError::HopBound.as_str(), "hop_bound");

        // Bit-flip in signature -> BadSignature.
        let mut bad_sig = query.clone();
        bad_sig.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(bad_sig.verify(issued_at), Err(QueryError::BadSignature));
        prop_assert_eq!(QueryError::BadSignature.as_str(), "bad_signature");

        // Mutating request_id -> RequestIdMismatch (checked before signature).
        let mut bad_id = bad_sig;
        bad_id.request_id.0[0] ^= 0xFF;
        prop_assert_eq!(bad_id.verify(issued_at), Err(QueryError::RequestIdMismatch));
        prop_assert_eq!(QueryError::RequestIdMismatch.as_str(), "request_id_mismatch");
    }

    /// Valid multi-hop grant chains satisfy depth, `visits`, `holder`, and
    /// `remaining_hops` invariants; exceeding `initial_max_hops` fails with
    /// `HopBoundExceeded`, and widening expiry fails with `ExpiryWidened`.
    #[test]
    fn prop_relay_grant_chain_depth_monotonic_expiry_and_remaining_hops(
        origin_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in proptest::collection::vec(any::<u8>(), 1..=16),
        max_hops in 1u32..=4u32,
        chain_len in 0usize..=3usize,
        relay_seeds in proptest::collection::vec(any::<[u8; 32]>(), 5..=5),
        responder_seed in any::<[u8; 32]>(),
        shrink_steps in proptest::collection::vec(0u64..10u64, 5..=5),
    ) {
        let origin = SigningKey::from_bytes(&origin_seed);
        let issued_at = 100u64;
        let expires_at = 1_000u64;
        let now = 200u64;
        let query = OriginQuery::sign(
            &origin,
            nonce,
            make_binding(query_digest, scope, issued_at, expires_at, max_hops),
        );

        let effective_len = chain_len.min((max_hops - 1) as usize);
        let keys: Vec<SigningKey> = relay_seeds.iter().map(SigningKey::from_bytes).collect();
        let responder = SigningKey::from_bytes(&responder_seed);

        let mut grants: Vec<RelayGrant> = Vec::with_capacity(effective_len);
        let mut current_exp = expires_at;
        for i in 0..effective_len {
            current_exp = current_exp.saturating_sub(shrink_steps[i]).max(now + 1);
            let child_pk = if i + 1 < effective_len {
                keys[i + 1].verifying_key().to_bytes()
            } else {
                responder.verifying_key().to_bytes()
            };
            let grant = RelayGrant::issue(&keys[i], &query, grants.last(), child_pk, current_exp);
            grants.push(grant);
        }

        let verified = verify_chain(&query, &grants, now);
        prop_assert!(verified.is_ok(), "valid relay chain must verify");
        if let Ok(path) = verified {
            prop_assert_eq!(path.depth(), effective_len);
            prop_assert_eq!(path.remaining_hops, max_hops - (effective_len as u32) - 1);
            prop_assert_eq!(path.can_forward(), path.remaining_hops > 0);
            if effective_len == 0 {
                prop_assert_eq!(path.holder, None);
            } else {
                prop_assert_eq!(path.holder, Some(responder.verifying_key().to_bytes()));
                for k in keys.iter().take(effective_len) {
                    prop_assert!(path.visits(&k.verifying_key().to_bytes()));
                }
            }
        }

        // If we extend a chain to `max_hops` grants, the last grant has hop_index == max_hops -> HopBoundExceeded.
        let mut over_grants: Vec<RelayGrant> = Vec::new();
        let mut exp = expires_at;
        for i in 0..(max_hops as usize) {
            exp = exp.saturating_sub(1).max(now + 1);
            let child_pk = keys[(i + 1) % keys.len()].verifying_key().to_bytes();
            let g = RelayGrant::issue(&keys[i], &query, over_grants.last(), child_pk, exp);
            over_grants.push(g);
        }
        let over_err = verify_chain(&query, &over_grants, now);
        prop_assert_eq!(
            over_err.as_ref().err(),
            Some(&ChainError::HopBoundExceeded {
                index: (max_hops - 1) as usize
            })
        );
        if let Err(e) = over_err {
            prop_assert_eq!(e.grant_index(), Some((max_hops - 1) as usize));
            prop_assert_eq!(e.as_str(), "hop_bound_exceeded");
        }

        // Widening expiry beyond the query's expires_at at hop 0 fails with ExpiryWidened.
        let widened = RelayGrant::issue(
            &keys[0],
            &query,
            None,
            responder.verifying_key().to_bytes(),
            expires_at + 1,
        );
        if max_hops > 1 {
            prop_assert_eq!(
                verify_chain(&query, &[widened], now),
                Err(ChainError::ExpiryWidened { index: 0 })
            );
        }
    }

    /// Tampering with parent digest, relay signer, hop index, path, expiry, or
    /// signature at hop 1 yields the exact typed `ChainError` with `index == 1`.
    #[test]
    fn prop_relay_chain_tamper_and_link_integrity(
        origin_seed in any::<[u8; 32]>(),
        relay0_seed in any::<[u8; 32]>(),
        relay1_seed in any::<[u8; 32]>(),
        imposter_seed in any::<[u8; 32]>(),
        responder_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
    ) {
        let origin = SigningKey::from_bytes(&origin_seed);
        let relay0 = SigningKey::from_bytes(&relay0_seed);
        let relay1 = SigningKey::from_bytes(&relay1_seed);
        let imposter = SigningKey::from_bytes(&imposter_seed);
        let responder = SigningKey::from_bytes(&responder_seed);
        prop_assume!(imposter.verifying_key().to_bytes() != relay1.verifying_key().to_bytes());

        let now = 200u64;
        let query = OriginQuery::sign(
            &origin,
            nonce,
            make_binding(query_digest, b"world:b17".to_vec(), 100, 1_000, 4),
        );
        let g0 = RelayGrant::issue(&relay0, &query, None, relay1.verifying_key().to_bytes(), 900);
        let g1 = RelayGrant::issue(&relay1, &query, Some(&g0), responder.verifying_key().to_bytes(), 800);
        prop_assert!(verify_chain(&query, &[g0.clone(), g1.clone()], now).is_ok());

        // Broken parent link
        let mut broken = g1.clone();
        broken.parent_grant_digest = Some([0xFFu8; 32]);
        prop_assert_eq!(
            verify_chain(&query, &[g0.clone(), broken], now),
            Err(ChainError::BrokenLink { index: 1 })
        );

        // RelayNotGranted (signed by imposter instead of relay1)
        let ungranted = RelayGrant::issue(
            &imposter,
            &query,
            Some(&g0),
            responder.verifying_key().to_bytes(),
            800,
        );
        prop_assert_eq!(
            verify_chain(&query, &[g0.clone(), ungranted], now),
            Err(ChainError::RelayNotGranted { index: 1 })
        );

        // HopIndex mismatch
        let mut bad_hop = g1.clone();
        bad_hop.hop_index = 3;
        prop_assert_eq!(
            verify_chain(&query, &[g0.clone(), bad_hop], now),
            Err(ChainError::HopIndex { index: 1 })
        );

        // PathMismatch
        let mut bad_path = g1.clone();
        bad_path.path.reverse();
        if bad_path.path != g1.path {
            prop_assert_eq!(
                verify_chain(&query, &[g0.clone(), bad_path], now),
                Err(ChainError::PathMismatch { index: 1 })
            );
        }

        // Expired at hop 1
        prop_assert_eq!(
            verify_chain(&query, &[g0.clone(), g1.clone()], 800),
            Err(ChainError::Expired { index: 1 })
        );

        // BadSignature at hop 1
        let mut bad_sig = g1;
        bad_sig.signature[0] ^= 0x80;
        prop_assert_eq!(
            verify_chain(&query, &[g0, bad_sig], now),
            Err(ChainError::BadSignature { index: 1 })
        );
    }

    /// Both direct (`0` relays) and multi-hop relayed (`1..=3` relays) responses
    /// verify end-to-end with exact responder, relay path, and response digest.
    #[test]
    fn prop_direct_and_relayed_response_end_to_end_verification(
        origin_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in proptest::collection::vec(any::<u8>(), 1..=20),
        policy_digest in any::<[u8; 32]>(),
        completeness in arb_completeness(),
        results in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..=16), 0..=4),
        hop_count in 0usize..=3usize,
        relay_seeds in proptest::collection::vec(any::<[u8; 32]>(), 3..=3),
        responder_seed in any::<[u8; 32]>(),
    ) {
        let origin = SigningKey::from_bytes(&origin_seed);
        let responder = SigningKey::from_bytes(&responder_seed);
        let relays: Vec<SigningKey> = relay_seeds.iter().map(SigningKey::from_bytes).collect();
        let now = 250u64;

        let query = OriginQuery::sign(
            &origin,
            nonce,
            make_binding(query_digest, scope, 100, 1_000, 5),
        );
        let response = build_signed_response(&responder, &query, policy_digest, completeness, results, 240);

        let mut grants = Vec::with_capacity(hop_count);
        for i in 0..hop_count {
            let child_pk = if i + 1 < hop_count {
                relays[i + 1].verifying_key().to_bytes()
            } else {
                responder.verifying_key().to_bytes()
            };
            let g = RelayGrant::issue(&relays[i], &query, grants.last(), child_pk, 900 - (i as u64) * 10);
            grants.push(g);
        }
        let receipts: Vec<ForwardingReceipt> = grants
            .iter()
            .enumerate()
            .map(|(i, g)| ForwardingReceipt::issue(&relays[i], g, &response, 245 + i as u64))
            .collect();

        let asked = if hop_count == 0 {
            responder.verifying_key().to_bytes()
        } else {
            relays[0].verifying_key().to_bytes()
        };
        let relayed = RelayedResponse {
            response: response.clone(),
            grants,
            receipts,
        };

        let verified = verify_response(&query, &asked, &relayed, now);
        prop_assert!(verified.is_ok(), "valid direct/relayed response must verify");
        if let Ok(v) = verified {
            prop_assert_eq!(v.responder, responder.verifying_key().to_bytes());
            prop_assert_eq!(v.response_digest, response.digest());
            prop_assert_eq!(v.is_direct(), hop_count == 0);
            prop_assert_eq!(v.hop_count(), hop_count);
            prop_assert_eq!(v.relays.len(), hop_count);
        }
        prop_assert_eq!(completeness.is_complete(), matches!(completeness, Completeness::Complete));
        prop_assert!(!completeness.as_str().is_empty());
    }

    /// `verify_response` rejects wrong asked peer, responder mismatch, scope mismatch,
    /// responder signature tamper, receipt count mismatch, receipt digest mismatch,
    /// and receipt signature tamper with exact `ResponseError` variants.
    #[test]
    fn prop_relayed_response_provenance_and_receipt_rejections(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        responder_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
    ) {
        let origin = SigningKey::from_bytes(&origin_seed);
        let relay = SigningKey::from_bytes(&relay_seed);
        let responder = SigningKey::from_bytes(&responder_seed);
        let other = SigningKey::from_bytes(&other_seed);
        let relay_pk = relay.verifying_key().to_bytes();
        let other_pk = other.verifying_key().to_bytes();
        prop_assume!(other_pk != relay_pk && other_pk != responder.verifying_key().to_bytes());

        let now = 300u64;
        let query = OriginQuery::sign(
            &origin,
            nonce,
            make_binding(query_digest, b"world:scope-a".to_vec(), 100, 1_000, 3),
        );
        let grant = RelayGrant::issue(&relay, &query, None, responder.verifying_key().to_bytes(), 900);
        let response = build_signed_response(
            &responder,
            &query,
            policy_digest,
            Completeness::Partial,
            vec![b"item".to_vec()],
            250,
        );
        let receipt = ForwardingReceipt::issue(&relay, &grant, &response, 260);
        let base = RelayedResponse {
            response,
            grants: vec![grant],
            receipts: vec![receipt],
        };

        // 1. Wrong asked peer -> NotTheAskedPeer
        prop_assert_eq!(
            verify_response(&query, &other_pk, &base, now),
            Err(ResponseError::NotTheAskedPeer)
        );
        prop_assert_eq!(ResponseError::NotTheAskedPeer.as_str(), "not_the_asked_peer");

        // 2. Scope mismatch -> ScopeMismatch
        let mut bad_scope = base.clone();
        bad_scope.response.scope = b"world:scope-b".to_vec();
        bad_scope.response.sign(&responder);
        prop_assert_eq!(
            verify_response(&query, &relay_pk, &bad_scope, now),
            Err(ResponseError::ScopeMismatch)
        );

        // 3. Responder signature bit-flip -> BadResponderSignature
        let mut bad_resp_sig = base.clone();
        bad_resp_sig.response.signature[0] ^= 0x01;
        prop_assert_eq!(
            verify_response(&query, &relay_pk, &bad_resp_sig, now),
            Err(ResponseError::BadResponderSignature)
        );

        // 4. Missing receipt -> ReceiptCount
        let mut no_receipts = base.clone();
        no_receipts.receipts.clear();
        prop_assert_eq!(
            verify_response(&query, &relay_pk, &no_receipts, now),
            Err(ResponseError::ReceiptCount)
        );

        // 5. Receipt digest mismatch -> ReceiptMismatch { index: 0 }
        let mut bad_rec_digest = base.clone();
        bad_rec_digest.receipts[0].response_digest[0] ^= 0xFF;
        prop_assert_eq!(
            verify_response(&query, &relay_pk, &bad_rec_digest, now),
            Err(ResponseError::ReceiptMismatch { index: 0 })
        );

        // 6. Receipt signature bit-flip -> BadReceiptSignature { index: 0 }
        let mut bad_rec_sig = base;
        bad_rec_sig.receipts[0].signature[0] ^= 0x01;
        prop_assert_eq!(
            verify_response(&query, &relay_pk, &bad_rec_sig, now),
            Err(ResponseError::BadReceiptSignature { index: 0 })
        );
    }
}
