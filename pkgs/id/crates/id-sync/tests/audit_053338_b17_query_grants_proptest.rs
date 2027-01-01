//! Property-based tests for `federation::slices::b17_query_grants` origin queries,
//! relay grant chains, and end-to-end relayed response verification.
//!
//! Run 169 audit batch (`id-sync-audit-053338-b17-query-grants-v1`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, OriginQuery, QueryError, RelayGrant,
    RelayedResponse, ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use proptest::prelude::*;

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
    fn prop_origin_query_verify_enforces_hop_bounds_and_expiry_window(
        origin_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        digest in any::<[u8; 32]>(),
        issued_at in 100u64..10_000,
        ttl in 1u64..1_000,
        max_hops in 0u32..16,
    ) {
        let sk = SigningKey::from_bytes(&origin_seed);
        let binding = make_binding(digest, b"world:test".to_vec(), issued_at, issued_at + ttl, max_hops);
        let query = OriginQuery::sign(&sk, nonce, binding);

        let valid_hops = max_hops >= 1 && max_hops <= HOP_CEILING;
        let res = query.verify(issued_at);
        if valid_hops {
            prop_assert_eq!(res, Ok(()));
            // At exact expiry -> Expired
            prop_assert_eq!(query.verify(issued_at + ttl), Err(QueryError::Expired));
        } else {
            prop_assert_eq!(res, Err(QueryError::HopBound));
        }

        // Tampering with signature always fails with BadSignature
        let mut tampered = query;
        tampered.signature[0] ^= 0x80;
        prop_assert_eq!(tampered.verify(issued_at), Err(QueryError::BadSignature));
    }

    #[test]
    fn prop_verify_chain_accepts_valid_multi_hop_and_tracks_remaining_hops(
        origin_seed in any::<[u8; 32]>(),
        relay1_seed in any::<[u8; 32]>(),
        relay2_seed in any::<[u8; 32]>(),
        leaf_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        depth in 1usize..=2,
        extra_hops in 0u32..=4,
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let r1_sk = SigningKey::from_bytes(&relay1_seed);
        let r2_sk = SigningKey::from_bytes(&relay2_seed);
        let leaf_sk = SigningKey::from_bytes(&leaf_seed);

        let max_hops = ((depth as u32) + 1 + extra_hops).min(HOP_CEILING);
        let binding = make_binding([1u8; 32], b"world:chain".to_vec(), 100, 500, max_hops);
        let query = OriginQuery::sign(&origin_sk, nonce, binding);

        let mut grants = Vec::new();
        let final_holder;
        if depth == 1 {
            let holder = leaf_sk.verifying_key().to_bytes();
            grants.push(RelayGrant::issue(&r1_sk, &query, None, holder, 450));
            final_holder = holder;
        } else {
            let r2_vk = r2_sk.verifying_key().to_bytes();
            let holder = leaf_sk.verifying_key().to_bytes();
            let g1 = RelayGrant::issue(&r1_sk, &query, None, r2_vk, 450);
            let g2 = RelayGrant::issue(&r2_sk, &query, Some(&g1), holder, 400);
            grants.push(g1);
            grants.push(g2);
            final_holder = holder;
        }

        let verified = verify_chain(&query, &grants, 200);
        prop_assert!(verified.is_ok());
        if let Ok(path) = verified {
            prop_assert_eq!(path.depth(), depth);
            prop_assert_eq!(path.holder, Some(final_holder));
            prop_assert_eq!(path.remaining_hops, max_hops - (depth as u32) - 1);
            prop_assert_eq!(path.can_forward(), path.remaining_hops > 0);
            prop_assert!(path.visits(&r1_sk.verifying_key().to_bytes()));
            if depth == 2 {
                prop_assert!(path.visits(&r2_sk.verifying_key().to_bytes()));
            }
        }
    }

    #[test]
    fn prop_verify_chain_rejects_expiry_widening_hop_exceeded_and_broken_link(
        origin_seed in any::<[u8; 32]>(),
        r1_seed in any::<[u8; 32]>(),
        r2_seed in any::<[u8; 32]>(),
        leaf_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let r1_sk = SigningKey::from_bytes(&r1_seed);
        let r2_sk = SigningKey::from_bytes(&r2_seed);
        let leaf_vk = SigningKey::from_bytes(&leaf_seed).verifying_key().to_bytes();
        let r2_vk = r2_sk.verifying_key().to_bytes();

        // 1. ExpiryWidened at index 0
        let q_wide = OriginQuery::sign(
            &origin_sk,
            nonce,
            make_binding([2u8; 32], b"s".to_vec(), 100, 300, 3),
        );
        let g_wide = RelayGrant::issue(&r1_sk, &q_wide, None, leaf_vk, 301);
        let res_wide = verify_chain(&q_wide, &[g_wide], 150);
        prop_assert_eq!(res_wide.clone(), Err(ChainError::ExpiryWidened { index: 0 }));
        prop_assert_eq!(res_wide.unwrap_err().grant_index(), Some(0));

        // 2. HopBoundExceeded at index 0 when max_hops == 1
        let q_hop1 = OriginQuery::sign(
            &origin_sk,
            nonce,
            make_binding([3u8; 32], b"s".to_vec(), 100, 300, 1),
        );
        let g_hop1 = RelayGrant::issue(&r1_sk, &q_hop1, None, leaf_vk, 250);
        prop_assert_eq!(
            verify_chain(&q_hop1, &[g_hop1], 150),
            Err(ChainError::HopBoundExceeded { index: 0 })
        );

        // 3. BrokenLink at index 1 when parent_grant_digest is corrupted
        let g1 = RelayGrant::issue(&r1_sk, &q_wide, None, r2_vk, 280);
        let mut g2 = RelayGrant::issue(&r2_sk, &q_wide, Some(&g1), leaf_vk, 260);
        g2.parent_grant_digest = Some([0xee; 32]);
        g2.sign(&r2_sk);
        let res_broken = verify_chain(&q_wide, &[g1, g2], 150);
        prop_assert_eq!(res_broken.clone(), Err(ChainError::BrokenLink { index: 1 }));
        prop_assert_eq!(res_broken.unwrap_err().grant_index(), Some(1));
    }

    #[test]
    fn prop_verify_response_direct_and_relayed_end_to_end(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        responder_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let relay_sk = SigningKey::from_bytes(&relay_seed);
        let resp_sk = SigningKey::from_bytes(&responder_seed);
        let relay_vk = relay_sk.verifying_key().to_bytes();
        let resp_vk = resp_sk.verifying_key().to_bytes();

        let scope = b"world:e2e".to_vec();
        let query = OriginQuery::sign(
            &origin_sk,
            nonce,
            make_binding([4u8; 32], scope.clone(), 100, 500, 3),
        );

        let mut response = SignedResponse {
            request_id: query.request_id,
            responder_id: resp_vk,
            scope,
            policy_digest,
            completeness: Completeness::Complete,
            results: vec![payload],
            generated_at: 200,
            signature: [0; 64],
        };
        response.sign(&resp_sk);

        // Direct response (0 grants, 0 receipts)
        let direct = RelayedResponse {
            response: response.clone(),
            grants: Vec::new(),
            receipts: Vec::new(),
        };
        let v_direct = verify_response(&query, &resp_vk, &direct, 250);
        prop_assert!(v_direct.is_ok());
        if let Ok(v) = v_direct {
            prop_assert!(v.is_direct());
            prop_assert_eq!(v.hop_count(), 0);
            prop_assert_eq!(v.responder, resp_vk);
            prop_assert_eq!(v.response_digest, response.digest());
        }

        // 1-hop relayed response
        let grant = RelayGrant::issue(&relay_sk, &query, None, resp_vk, 450);
        let receipt = ForwardingReceipt::issue(&relay_sk, &grant, &response, 210);
        let relayed = RelayedResponse {
            response: response.clone(),
            grants: vec![grant],
            receipts: vec![receipt],
        };
        let v_relayed = verify_response(&query, &relay_vk, &relayed, 250);
        prop_assert!(v_relayed.is_ok());
        if let Ok(v) = v_relayed {
            prop_assert!(!v.is_direct());
            prop_assert_eq!(v.hop_count(), 1);
            prop_assert_eq!(v.relays, vec![relay_vk]);
            prop_assert_eq!(v.responder, resp_vk);
            prop_assert_eq!(v.response_digest, response.digest());
        }
    }

    #[test]
    fn prop_verify_response_rejects_receipt_count_scope_responder_and_signature_tamper(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        resp_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let relay_sk = SigningKey::from_bytes(&relay_seed);
        let resp_sk = SigningKey::from_bytes(&resp_seed);
        let other_vk = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();
        let relay_vk = relay_sk.verifying_key().to_bytes();
        let resp_vk = resp_sk.verifying_key().to_bytes();
        prop_assume!(other_vk != relay_vk && other_vk != resp_vk);

        let scope = b"world:strict".to_vec();
        let query = OriginQuery::sign(
            &origin_sk,
            nonce,
            make_binding([5u8; 32], scope.clone(), 100, 500, 3),
        );
        let mut response = SignedResponse {
            request_id: query.request_id,
            responder_id: resp_vk,
            scope,
            policy_digest: [9u8; 32],
            completeness: Completeness::Partial,
            results: vec![b"item".to_vec()],
            generated_at: 200,
            signature: [0; 64],
        };
        response.sign(&resp_sk);

        let grant = RelayGrant::issue(&relay_sk, &query, None, resp_vk, 450);
        let receipt = ForwardingReceipt::issue(&relay_sk, &grant, &response, 210);

        // 1. NotTheAskedPeer
        let base = RelayedResponse {
            response: response.clone(),
            grants: vec![grant.clone()],
            receipts: vec![receipt.clone()],
        };
        prop_assert_eq!(
            verify_response(&query, &other_vk, &base, 250),
            Err(ResponseError::NotTheAskedPeer)
        );

        // 2. ReceiptCount mismatch
        let mut missing_receipt = base.clone();
        missing_receipt.receipts.clear();
        prop_assert_eq!(
            verify_response(&query, &relay_vk, &missing_receipt, 250),
            Err(ResponseError::ReceiptCount)
        );

        // 3. ScopeMismatch
        let mut bad_scope = base.clone();
        bad_scope.response.scope = b"world:wrong".to_vec();
        bad_scope.response.sign(&resp_sk);
        prop_assert_eq!(
            verify_response(&query, &relay_vk, &bad_scope, 250),
            Err(ResponseError::ScopeMismatch)
        );

        // 4. BadResponderSignature
        let mut bad_resp_sig = base.clone();
        bad_resp_sig.response.signature[0] ^= 0xff;
        prop_assert_eq!(
            verify_response(&query, &relay_vk, &bad_resp_sig, 250),
            Err(ResponseError::BadResponderSignature)
        );

        // 5. BadReceiptSignature
        let mut bad_rcpt_sig = base;
        bad_rcpt_sig.receipts[0].signature[0] ^= 0xff;
        prop_assert_eq!(
            verify_response(&query, &relay_vk, &bad_rcpt_sig, 250),
            Err(ResponseError::BadReceiptSignature { index: 0 })
        );
    }
}
