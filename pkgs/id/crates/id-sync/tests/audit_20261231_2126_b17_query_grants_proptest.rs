//! Property-based audit tests for `id_sync::federation::slices::b17_query_grants`.
//!
//! Covers signed `OriginQuery` verification, multi-hop `RelayGrant` chains,
//! `SignedResponse` + `ForwardingReceipt` verification, hop-bound enforcement,
//! monotonic expiry narrowing, tamper detection, and error classification.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, OriginQuery, QueryError, RelayGrant,
    RelayedResponse, ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::{OriginNonce, PeerKey, QueryBinding};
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

fn key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn make_binding(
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
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Validly signed `OriginQuery` verifies strictly before `expires_at` and
    /// fails with `QueryError::Expired` at or after `expires_at`.
    #[test]
    fn origin_query_valid_window_and_expiry_boundary(
        origin_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        query_digest in arb_bytes32(),
        scope in arb_scope(),
        issued_at in 0u64..=1_000_000,
        ttl in 1u64..=100_000,
        max_hops in 1u32..=HOP_CEILING,
        offset_before in 0u64..=100_000,
        offset_after in 0u64..=100_000,
    ) {
        let origin_key = key_from_seed(origin_seed);
        let binding = make_binding(query_digest, scope, issued_at, ttl, max_hops);
        let query = OriginQuery::sign(&origin_key, nonce, binding.clone());

        let valid_now = issued_at.saturating_add(offset_before % ttl);
        prop_assert_eq!(query.verify(valid_now), Ok(()));

        let expired_now = binding.expires_at.saturating_add(offset_after);
        prop_assert_eq!(query.verify(expired_now), Err(QueryError::Expired));
        prop_assert_eq!(QueryError::Expired.as_str(), "expired");

        // Digest and preimage are deterministic.
        prop_assert_eq!(query.preimage(), query.preimage());
        prop_assert_eq!(query.digest(), query.digest());
    }

    /// `OriginQuery::verify` rejects `initial_max_hops == 0`,
    /// `initial_max_hops > HOP_CEILING`, `expires_at <= issued_at`,
    /// tampered `request_id`, and corrupted signatures.
    #[test]
    fn origin_query_rejects_invalid_bounds_and_tampering(
        origin_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        query_digest in arb_bytes32(),
        scope in arb_scope(),
        issued_at in 10u64..=1_000_000,
        ttl in 1u64..=10_000,
        over_hops in (HOP_CEILING + 1)..=(HOP_CEILING + 64),
        flip_byte in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let origin_key = key_from_seed(origin_seed);

        let zero_hops = OriginQuery::sign(
            &origin_key,
            nonce,
            make_binding(query_digest, scope.clone(), issued_at, ttl, 0),
        );
        prop_assert_eq!(zero_hops.verify(issued_at), Err(QueryError::HopBound));

        let too_many_hops = OriginQuery::sign(
            &origin_key,
            nonce,
            make_binding(query_digest, scope.clone(), issued_at, ttl, over_hops),
        );
        prop_assert_eq!(too_many_hops.verify(issued_at), Err(QueryError::HopBound));

        let non_positive_ttl = OriginQuery::sign(
            &origin_key,
            nonce,
            QueryBinding {
                query_digest,
                scope: scope.clone(),
                issued_at,
                expires_at: issued_at,
                initial_max_hops: 1,
            },
        );
        prop_assert_eq!(non_positive_ttl.verify(issued_at.saturating_sub(1)), Err(QueryError::Expired));

        let mut bad_id = OriginQuery::sign(
            &origin_key,
            nonce,
            make_binding(query_digest, scope.clone(), issued_at, ttl, 2),
        );
        bad_id.request_id.0[0] ^= 0xFF;
        prop_assert_eq!(bad_id.verify(issued_at), Err(QueryError::RequestIdMismatch));

        let mut bad_sig = OriginQuery::sign(
            &origin_key,
            nonce,
            make_binding(query_digest, scope, issued_at, ttl, 2),
        );
        bad_sig.signature[flip_byte] ^= flip_mask;
        prop_assert_eq!(bad_sig.verify(issued_at), Err(QueryError::BadSignature));
    }

    /// Valid multi-hop `RelayGrant` chains of depth `0..max_hops` verify with
    /// exact `GrantPath` relays, holder, `depth()`, `remaining_hops`, and
    /// `can_forward()`, and a direct or relayed `RelayedResponse` verifies cleanly.
    #[test]
    fn valid_chain_and_relayed_response_round_trip(
        origin_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        query_digest in arb_bytes32(),
        scope in arb_scope(),
        policy_digest in arb_bytes32(),
        completeness in arb_completeness(),
        results in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=24), 0..=4),
        issued_at in 100u64..=500_000,
        ttl in 100u64..=50_000,
        max_hops in 1u32..=5,
        depth in 0usize..=4,
        hop_seeds in prop::collection::vec(arb_bytes32(), 5),
        responder_seed in arb_bytes32(),
    ) {
        // `verify_chain` requires `grant.hop_index < max_hops` (1-based), so
        // valid chains have `actual_depth <= max_hops - 1`.
        let actual_depth = depth.min(usize::try_from(max_hops - 1).unwrap());
        let origin_key = key_from_seed(origin_seed);
        let binding = make_binding(query_digest, scope.clone(), issued_at, ttl, max_hops);
        let query = OriginQuery::sign(&origin_key, nonce, binding.clone());

        let responder_key = key_from_seed(responder_seed);
        let responder_pk: PeerKey = responder_key.verifying_key().to_bytes();

        let relay_keys: Vec<SigningKey> = hop_seeds.into_iter().take(actual_depth).map(key_from_seed).collect();
        let relay_pks: Vec<PeerKey> = relay_keys.iter().map(|k| k.verifying_key().to_bytes()).collect();

        let mut grants = Vec::with_capacity(actual_depth);
        let mut current_expiry = binding.expires_at;
        for idx in 0..actual_depth {
            let child_pk = if idx + 1 < actual_depth {
                relay_pks[idx + 1]
            } else {
                responder_pk
            };
            // Narrow expiry monotonically while keeping it strictly above issued_at.
            current_expiry = current_expiry.saturating_sub(1).max(issued_at.saturating_add(1));
            let grant = RelayGrant::issue(
                &relay_keys[idx],
                &query,
                grants.last(),
                child_pk,
                current_expiry,
            );
            grants.push(grant);
        }

        let now = issued_at;
        let expected_remaining = max_hops.saturating_sub(
            u32::try_from(actual_depth).unwrap().saturating_add(1),
        );

        let gp = verify_chain(&query, &grants, now).unwrap();
        prop_assert_eq!(gp.depth(), actual_depth);
        prop_assert_eq!(gp.relays.as_slice(), relay_pks.as_slice());
        prop_assert_eq!(gp.remaining_hops, expected_remaining);
        prop_assert_eq!(gp.can_forward(), expected_remaining > 0);

        let mut resp = SignedResponse {
            request_id: query.request_id,
            responder_id: responder_pk,
            scope,
            policy_digest,
            completeness,
            results,
            generated_at: now,
            signature: [0u8; 64],
        };
        resp.sign(&responder_key);
        let expected_digest = resp.digest();

        if actual_depth == 0 {
            prop_assert_eq!(gp.holder, None);
            let relayed = RelayedResponse {
                response: resp,
                grants: Vec::new(),
                receipts: Vec::new(),
            };
            let verified = verify_response(&query, &responder_pk, &relayed, now).unwrap();
            prop_assert!(verified.is_direct());
            prop_assert_eq!(verified.hop_count(), 0);
            prop_assert_eq!(verified.responder, responder_pk);
            prop_assert_eq!(verified.response_digest, expected_digest);
        } else {
            prop_assert_eq!(gp.holder, Some(responder_pk));
            for pk in &relay_pks {
                prop_assert!(gp.visits(pk));
            }
            let receipts: Vec<ForwardingReceipt> = relay_keys
                .iter()
                .zip(grants.iter())
                .map(|(rk, g)| ForwardingReceipt::issue(rk, g, &resp, now))
                .collect();

            let relayed = RelayedResponse {
                response: resp,
                grants,
                receipts,
            };
            let asked_peer = relay_pks[0];
            let verified = verify_response(&query, &asked_peer, &relayed, now).unwrap();
            prop_assert!(!verified.is_direct());
            prop_assert_eq!(verified.hop_count(), actual_depth);
            prop_assert_eq!(verified.responder, responder_pk);
            prop_assert_eq!(verified.relays, relay_pks);
            prop_assert_eq!(verified.response_digest, expected_digest);
        }

        // Completeness helper invariants.
        prop_assert_eq!(completeness.is_complete(), completeness == Completeness::Complete);
        prop_assert!(!completeness.as_str().is_empty());
    }

    /// Widening expiry on a relay grant or exceeding `initial_max_hops` is
    /// deterministically rejected with the matching `ChainError` and `grant_index()`.
    #[test]
    fn chain_rejects_expiry_widening_and_hop_overflow(
        origin_seed in arb_bytes32(),
        relay1_seed in arb_bytes32(),
        relay2_seed in arb_bytes32(),
        responder_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        query_digest in arb_bytes32(),
        scope in arb_scope(),
        issued_at in 100u64..=100_000,
        ttl in 10u64..=10_000,
        widen_by in 1u64..=1_000,
    ) {
        let origin_key = key_from_seed(origin_seed);
        let relay1_key = key_from_seed(relay1_seed);
        let relay2_key = key_from_seed(relay2_seed);
        let responder_pk = key_from_seed(responder_seed).verifying_key().to_bytes();

        // max_hops = 2: hop_index 1 is allowed (so index 0 tests ExpiryWidened),
        // while hop_index 2 hits HopBoundExceeded at index 1.
        let binding = make_binding(query_digest, scope, issued_at, ttl, 2);
        let query = OriginQuery::sign(&origin_key, nonce, binding.clone());

        let widened = RelayGrant::issue(
            &relay1_key,
            &query,
            None,
            responder_pk,
            binding.expires_at.saturating_add(widen_by),
        );
        let widen_err = verify_chain(&query, &[widened], issued_at).unwrap_err();
        prop_assert_eq!(widen_err, ChainError::ExpiryWidened { index: 0 });
        prop_assert_eq!(widen_err.grant_index(), Some(0));

        let g0 = RelayGrant::issue(
            &relay1_key,
            &query,
            None,
            relay2_key.verifying_key().to_bytes(),
            binding.expires_at,
        );
        let g1 = RelayGrant::issue(
            &relay2_key,
            &query,
            Some(&g0),
            responder_pk,
            binding.expires_at,
        );
        let hop_err = verify_chain(&query, &[g0, g1], issued_at).unwrap_err();
        prop_assert_eq!(hop_err, ChainError::HopBoundExceeded { index: 1 });
        prop_assert_eq!(hop_err.grant_index(), Some(1));
    }

    /// `verify_response` rejects receipt-count mismatches, wrong asked peer,
    /// and corrupted receipt signatures.
    #[test]
    fn response_verification_rejects_mismatches_and_bad_receipts(
        origin_seed in arb_bytes32(),
        relay_seed in arb_bytes32(),
        responder_seed in arb_bytes32(),
        other_peer_seed in arb_bytes32(),
        nonce in arb_bytes32(),
        query_digest in arb_bytes32(),
        scope in arb_scope(),
        issued_at in 100u64..=100_000,
        ttl in 10u64..=10_000,
        flip_byte in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let origin_key = key_from_seed(origin_seed);
        let relay_key = key_from_seed(relay_seed);
        let responder_key = key_from_seed(responder_seed);
        let relay_pk = relay_key.verifying_key().to_bytes();
        let responder_pk = responder_key.verifying_key().to_bytes();
        let other_pk = key_from_seed(other_peer_seed).verifying_key().to_bytes();

        let binding = make_binding(query_digest, scope.clone(), issued_at, ttl, 2);
        let query = OriginQuery::sign(&origin_key, nonce, binding.clone());
        let grant = RelayGrant::issue(&relay_key, &query, None, responder_pk, binding.expires_at);

        let mut resp = SignedResponse {
            request_id: query.request_id,
            responder_id: responder_pk,
            scope,
            policy_digest: [7u8; 32],
            completeness: Completeness::Partial,
            results: vec![vec![1, 2, 3]],
            generated_at: issued_at,
            signature: [0u8; 64],
        };
        resp.sign(&responder_key);

        // Missing receipt -> ReceiptCount.
        let missing_receipt = RelayedResponse {
            response: resp.clone(),
            grants: vec![grant.clone()],
            receipts: Vec::new(),
        };
        prop_assert_eq!(
            verify_response(&query, &relay_pk, &missing_receipt, issued_at),
            Err(ResponseError::ReceiptCount)
        );

        // Wrong asked peer -> NotTheAskedPeer (when distinct from relay_pk).
        let receipt = ForwardingReceipt::issue(&relay_key, &grant, &resp, issued_at);
        if other_pk != relay_pk {
            let valid_relayed = RelayedResponse {
                response: resp.clone(),
                grants: vec![grant.clone()],
                receipts: vec![receipt.clone()],
            };
            prop_assert_eq!(
                verify_response(&query, &other_pk, &valid_relayed, issued_at),
                Err(ResponseError::NotTheAskedPeer)
            );
        }

        // Corrupted receipt signature -> BadReceiptSignature { index: 0 }.
        let mut bad_receipt = receipt;
        bad_receipt.signature[flip_byte] ^= flip_mask;
        let bad_receipt_relayed = RelayedResponse {
            response: resp,
            grants: vec![grant],
            receipts: vec![bad_receipt],
        };
        prop_assert_eq!(
            verify_response(&query, &relay_pk, &bad_receipt_relayed, issued_at),
            Err(ResponseError::BadReceiptSignature { index: 0 })
        );
    }
}

#[test]
fn query_error_and_response_error_as_str_are_non_empty() {
    let q_errs = [
        QueryError::RequestIdMismatch,
        QueryError::BadSignature,
        QueryError::HopBound,
        QueryError::Expired,
    ];
    for err in q_errs {
        assert!(!err.as_str().is_empty());
        assert_eq!(ChainError::Query(err).grant_index(), None);
        assert!(!ChainError::Query(err).as_str().is_empty());
    }

    let r_errs = [
        ResponseError::NotTheAskedPeer,
        ResponseError::ResponderMismatch,
        ResponseError::WrongRequest,
        ResponseError::ScopeMismatch,
        ResponseError::BadResponderSignature,
        ResponseError::ReceiptCount,
        ResponseError::ReceiptMismatch { index: 0 },
        ResponseError::BadReceiptSignature { index: 0 },
    ];
    for err in r_errs {
        assert!(!err.as_str().is_empty());
    }
}

#[test]
fn origin_query_sign_sets_matching_origin_and_nonce() {
    let key = key_from_seed([42u8; 32]);
    let nonce: OriginNonce = [9u8; 32];
    let binding = make_binding([1u8; 32], b"world:alpha".to_vec(), 10, 50, 2);
    let query = OriginQuery::sign(&key, nonce, binding);
    assert_eq!(query.origin, key.verifying_key().to_bytes());
    assert_eq!(query.nonce, nonce);
    assert_eq!(query.verify(10), Ok(()));
}
