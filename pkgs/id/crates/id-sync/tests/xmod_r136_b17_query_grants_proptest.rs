//! Property-based audit suite for `id-sync` slice B17 (`b17_query_grants`).
//!
//! Verifies `OriginQuery` request-id derivation, signature, hop-bound, and expiry
//! boundaries; `RelayGrant` chain depth accounting and monotonic expiry narrowing;
//! and direct vs. relayed `SignedResponse`/`ForwardingReceipt` end-to-end provenance
//! (Refs #10249, #4406).

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, OriginQuery, QueryError, RelayGrant,
    RelayedResponse, ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use proptest::prelude::*;

fn derive_signing_key(tag: u8, mut seed: [u8; 32]) -> SigningKey {
    seed[0] = tag;
    SigningKey::from_bytes(&seed)
}

proptest! {
    #[test]
    fn prop_origin_query_hop_bound_and_expiry_boundaries(
        key_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..32),
        issued_at in 100u64..10_000,
        ttl in 1u64..5_000,
        max_hops in 1u32..=HOP_CEILING,
    ) {
        let origin_sk = derive_signing_key(1, key_seed);
        let expires_at = issued_at + ttl;
        let binding = QueryBinding {
            query_digest,
            scope: scope.clone(),
            issued_at,
            expires_at,
            initial_max_hops: max_hops,
        };
        let query = OriginQuery::sign(&origin_sk, nonce, binding.clone());

        prop_assert_eq!(query.verify(issued_at), Ok(()));
        prop_assert_eq!(query.verify(expires_at - 1), Ok(()));
        prop_assert_eq!(query.verify(expires_at), Err(QueryError::Expired));

        let mut bad_id = query.clone();
        bad_id.request_id.0[0] ^= 0x01;
        prop_assert_eq!(bad_id.verify(issued_at), Err(QueryError::RequestIdMismatch));

        let mut bad_sig = query;
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(bad_sig.verify(issued_at), Err(QueryError::BadSignature));

        let zero_hop = OriginQuery::sign(
            &origin_sk,
            nonce,
            QueryBinding {
                initial_max_hops: 0,
                ..binding.clone()
            },
        );
        prop_assert_eq!(zero_hop.verify(issued_at), Err(QueryError::HopBound));

        let over_hop = OriginQuery::sign(
            &origin_sk,
            nonce,
            QueryBinding {
                initial_max_hops: HOP_CEILING + 1,
                ..binding
            },
        );
        prop_assert_eq!(over_hop.verify(issued_at), Err(QueryError::HopBound));
    }

    #[test]
    fn prop_relay_grant_chain_depth_and_expiry_narrowing(
        key_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        depth in 1usize..=4,
        extra_hops in 1u32..=3,
        issued_at in 100u64..5_000,
        ttl in 100u64..5_000,
        shrink_steps in prop::collection::vec(0u64..10, 4),
    ) {
        let origin_sk = derive_signing_key(1, key_seed);
        let depth_u32 = u32::try_from(depth).unwrap_or(1);
        let max_hops = (depth_u32 + extra_hops).min(HOP_CEILING);
        let expires_at = issued_at + ttl;
        let query = OriginQuery::sign(
            &origin_sk,
            nonce,
            QueryBinding {
                query_digest: [0x55u8; 32],
                scope: b"scope:b17".to_vec(),
                issued_at,
                expires_at,
                initial_max_hops: max_hops,
            },
        );

        let mut relay_keys = Vec::with_capacity(depth + 1);
        for i in 0..=depth {
            let tag = u8::try_from(i + 10).unwrap_or(10);
            relay_keys.push(derive_signing_key(tag, key_seed));
        }

        let mut grants = Vec::with_capacity(depth);
        let mut current_exp = expires_at;
        for i in 0..depth {
            let step = shrink_steps.get(i).copied().unwrap_or(0);
            current_exp = current_exp.saturating_sub(step).max(issued_at + 1);
            let child_pk = relay_keys[i + 1].verifying_key().to_bytes();
            let grant = RelayGrant::issue(
                &relay_keys[i],
                &query,
                grants.last(),
                child_pk,
                current_exp,
            );
            grants.push(grant);
        }

        let path_res = verify_chain(&query, &grants, issued_at);
        let Ok(path) = path_res else {
            return Err(TestCaseError::fail("expected valid grant chain to verify"));
        };
        let responder_pk = relay_keys[depth].verifying_key().to_bytes();
        prop_assert_eq!(path.depth(), depth);
        prop_assert_eq!(path.holder, Some(responder_pk));
        prop_assert_eq!(path.remaining_hops, max_hops - (depth_u32 + 1));
        prop_assert_eq!(path.can_forward(), path.remaining_hops > 0);
        for rk in relay_keys.iter().take(depth) {
            prop_assert!(path.visits(&rk.verifying_key().to_bytes()));
        }

        // Widening expiry beyond the inherited ceiling must be rejected at the offending index.
        let last_idx = depth - 1;
        let inherited = if last_idx == 0 {
            query.binding.expires_at
        } else {
            grants[last_idx - 1].expires_at
        };
        let mut widened = grants.clone();
        widened[last_idx].expires_at = inherited + 1;
        widened[last_idx].sign(&relay_keys[last_idx]);
        prop_assert_eq!(
            verify_chain(&query, &widened, issued_at),
            Err(ChainError::ExpiryWidened { index: last_idx })
        );

        // Corrupting the first grant's signature must fail with BadSignature at index 0.
        let mut bad_sig = grants;
        bad_sig[0].signature[0] ^= 0x80;
        prop_assert_eq!(
            verify_chain(&query, &bad_sig, issued_at),
            Err(ChainError::BadSignature { index: 0 })
        );
    }

    #[test]
    fn prop_relayed_and_direct_response_end_to_end_verification(
        key_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        depth in 0usize..=3,
        completeness_idx in 0u8..=2,
        scope in prop::collection::vec(any::<u8>(), 1..24),
        policy_digest in any::<[u8; 32]>(),
        results in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..16), 0..4),
    ) {
        let origin_sk = derive_signing_key(1, key_seed);
        let issued_at = 1_000u64;
        let expires_at = 2_000u64;
        let depth_u32 = u32::try_from(depth).unwrap_or(0);
        let max_hops = (depth_u32 + 2).min(HOP_CEILING);
        let query = OriginQuery::sign(
            &origin_sk,
            nonce,
            QueryBinding {
                query_digest: [0x33u8; 32],
                scope: scope.clone(),
                issued_at,
                expires_at,
                initial_max_hops: max_hops,
            },
        );

        let mut peer_keys = Vec::with_capacity(depth + 1);
        for i in 0..=depth {
            let tag = u8::try_from(i + 20).unwrap_or(20);
            peer_keys.push(derive_signing_key(tag, key_seed));
        }
        let asked_pk = peer_keys[0].verifying_key().to_bytes();
        let responder_sk = &peer_keys[depth];
        let responder_pk = responder_sk.verifying_key().to_bytes();

        let mut grants = Vec::with_capacity(depth);
        for i in 0..depth {
            let child_pk = peer_keys[i + 1].verifying_key().to_bytes();
            let grant = RelayGrant::issue(
                &peer_keys[i],
                &query,
                grants.last(),
                child_pk,
                expires_at - u64::try_from(i).unwrap_or(0),
            );
            grants.push(grant);
        }

        let completeness = match completeness_idx {
            0 => Completeness::Unstated,
            1 => Completeness::Partial,
            _ => Completeness::Complete,
        };
        let mut response = SignedResponse {
            request_id: query.request_id,
            responder_id: responder_pk,
            scope: scope.clone(),
            policy_digest,
            completeness,
            results,
            generated_at: issued_at + 10,
            signature: [0u8; 64],
        };
        response.sign(responder_sk);

        let mut receipts = Vec::with_capacity(depth);
        for (i, grant) in grants.iter().enumerate() {
            receipts.push(ForwardingReceipt::issue(
                &peer_keys[i],
                grant,
                &response,
                issued_at + 20 + u64::try_from(i).unwrap_or(0),
            ));
        }

        let relayed = RelayedResponse {
            response: response.clone(),
            grants: grants.clone(),
            receipts: receipts.clone(),
        };
        let verified_res = verify_response(&query, &asked_pk, &relayed, issued_at);
        let Ok(verified) = verified_res else {
            return Err(TestCaseError::fail("expected valid response to verify"));
        };
        prop_assert_eq!(verified.responder, responder_pk);
        prop_assert_eq!(verified.is_direct(), depth == 0);
        prop_assert_eq!(verified.hop_count(), depth);
        prop_assert_eq!(verified.response_digest, response.digest());

        // Mismatched scope must be rejected even if validly signed by the responder.
        let mut wrong_scope = relayed.clone();
        wrong_scope.response.scope.push(0xFF);
        wrong_scope.response.sign(responder_sk);
        prop_assert_eq!(
            verify_response(&query, &asked_pk, &wrong_scope, issued_at),
            Err(ResponseError::ScopeMismatch)
        );

        // Tampered responder signature must be rejected.
        let mut bad_resp_sig = relayed.clone();
        bad_resp_sig.response.signature[0] ^= 0x01;
        prop_assert_eq!(
            verify_response(&query, &asked_pk, &bad_resp_sig, issued_at),
            Err(ResponseError::BadResponderSignature)
        );

        if depth > 0 {
            let mut missing_receipt = relayed.clone();
            missing_receipt.receipts.pop();
            prop_assert_eq!(
                verify_response(&query, &asked_pk, &missing_receipt, issued_at),
                Err(ResponseError::ReceiptCount)
            );

            let mut bad_receipt_sig = relayed;
            bad_receipt_sig.receipts[0].signature[0] ^= 0x01;
            prop_assert_eq!(
                verify_response(&query, &asked_pk, &bad_receipt_sig, issued_at),
                Err(ResponseError::BadReceiptSignature { index: 0 })
            );
        }
    }
}
