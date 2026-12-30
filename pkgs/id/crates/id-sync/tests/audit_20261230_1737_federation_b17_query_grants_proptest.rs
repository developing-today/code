//! Property-based tests for [`id_sync::federation::slices::b17_query_grants`].
//!
//! Covers [`OriginQuery`] verification and hop-bound/expiry limits,
//! multi-hop [`RelayGrant`] chains with expiry narrowing and [`GrantPath`]
//! invariants, direct and relayed [`verify_response`] provenance checks,
//! and tamper rejection across grants, responses, and [`ForwardingReceipt`]s.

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
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn origin_query_enforces_hop_bounds_expiry_and_tamper_detection(
        origin_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 0..=32),
        issued_at in 10_u64..=10_000_u64,
        ttl in 1_u64..=5_000_u64,
        max_hops in 1_u32..=HOP_CEILING,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let expires_at = issued_at + ttl;
        let query = OriginQuery::sign(
            &origin_key,
            nonce,
            make_binding(query_digest, scope.clone(), issued_at, expires_at, max_hops),
        );

        prop_assert_eq!(query.verify(issued_at), Ok(()));
        prop_assert_eq!(query.verify(expires_at - 1), Ok(()));
        prop_assert_eq!(query.verify(expires_at), Err(QueryError::Expired));

        // Zero hops and above-ceiling hops are rejected.
        let zero_hop = OriginQuery::sign(
            &origin_key,
            nonce,
            make_binding(query_digest, scope.clone(), issued_at, expires_at, 0),
        );
        prop_assert_eq!(zero_hop.verify(issued_at), Err(QueryError::HopBound));
        prop_assert_eq!(QueryError::HopBound.as_str(), "hop_bound");

        let over_hop = OriginQuery::sign(
            &origin_key,
            nonce,
            make_binding(query_digest, scope, issued_at, expires_at, HOP_CEILING + 1),
        );
        prop_assert_eq!(over_hop.verify(issued_at), Err(QueryError::HopBound));

        // Mutating request_id triggers RequestIdMismatch.
        let mut bad_id = query.clone();
        bad_id.request_id.0[0] ^= 0xFF;
        prop_assert_eq!(bad_id.verify(issued_at), Err(QueryError::RequestIdMismatch));

        // Mutating signature triggers BadSignature.
        let mut bad_sig = query;
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(bad_sig.verify(issued_at), Err(QueryError::BadSignature));
    }

    #[test]
    fn two_hop_relayed_response_verifies_and_rejects_chain_or_receipt_tampering(
        origin_seed in any::<[u8; 32]>(),
        relay1_seed in any::<[u8; 32]>(),
        relay2_seed in any::<[u8; 32]>(),
        responder_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..=24),
        issued_at in 100_u64..=5_000_u64,
        span in 50_u64..=1_000_u64,
        completeness_idx in 0_u8..=2_u8,
    ) {
        prop_assume!(
            relay1_seed != relay2_seed
                && relay1_seed != responder_seed
                && relay2_seed != responder_seed
        );

        let origin = SigningKey::from_bytes(&origin_seed);
        let relay1 = SigningKey::from_bytes(&relay1_seed);
        let relay2 = SigningKey::from_bytes(&relay2_seed);
        let responder = SigningKey::from_bytes(&responder_seed);

        let r1_vk = relay1.verifying_key().to_bytes();
        let r2_vk = relay2.verifying_key().to_bytes();
        let resp_vk = responder.verifying_key().to_bytes();

        let expires_at = issued_at + span;
        let now = issued_at + 10;
        let query = OriginQuery::sign(
            &origin,
            nonce,
            make_binding([3u8; 32], scope.clone(), issued_at, expires_at, 3),
        );

        // Direct response (no grants, no receipts) verifies when responder == asked.
        let completeness = match completeness_idx {
            0 => Completeness::Unstated,
            1 => Completeness::Partial,
            _ => Completeness::Complete,
        };
        prop_assert_eq!(completeness.is_complete(), completeness == Completeness::Complete);

        let mut direct_resp = SignedResponse {
            request_id: query.request_id,
            responder_id: resp_vk,
            scope: scope.clone(),
            policy_digest: [5u8; 32],
            completeness,
            results: vec![b"row-1".to_vec()],
            generated_at: now,
            signature: [0u8; 64],
        };
        direct_resp.sign(&responder);

        let direct = RelayedResponse {
            response: direct_resp.clone(),
            grants: vec![],
            receipts: vec![],
        };
        let verified_direct = verify_response(&query, &resp_vk, &direct, now)
            .map_err(|e| TestCaseError::fail(format!("direct verify failed: {}", e.as_str())))?;
        prop_assert!(verified_direct.is_direct());
        prop_assert_eq!(verified_direct.hop_count(), 0);
        prop_assert_eq!(verified_direct.responder, resp_vk);

        // Two-hop grant chain: relay1 -> relay2 -> responder with monotonically narrowing expiry.
        let g1_exp = expires_at - 10;
        let g2_exp = g1_exp - 10;
        let g1 = RelayGrant::issue(&relay1, &query, None, r2_vk, g1_exp);
        let g2 = RelayGrant::issue(&relay2, &query, Some(&g1), resp_vk, g2_exp);

        let path = verify_chain(&query, &[g1.clone(), g2.clone()], now)
            .map_err(|e| TestCaseError::fail(format!("chain verify failed: {}", e.as_str())))?;
        prop_assert_eq!(path.depth(), 2);
        prop_assert_eq!(path.holder, Some(resp_vk));
        prop_assert_eq!(path.remaining_hops, 0);
        prop_assert!(!path.can_forward());
        prop_assert!(path.visits(&r1_vk));
        prop_assert!(path.visits(&r2_vk));
        prop_assert!(!path.visits(&resp_vk));

        // A 3rd grant exceeds initial_max_hops = 3 (hop_index 3 >= 3).
        let g3 = RelayGrant::issue(&responder, &query, Some(&g2), r1_vk, g2_exp);
        let over_err = verify_chain(&query, &[g1.clone(), g2.clone(), g3], now);
        // Result<GrantPath, ChainError> is not Copy; compare by reference so
        // over_err remains usable below.
        prop_assert_eq!(&over_err, &Err(ChainError::HopBoundExceeded { index: 2 }));
        if let Err(err) = over_err {
            prop_assert_eq!(err.grant_index(), Some(2));
        }

        // Valid relayed response with matching receipts.
        let rcpt1 = ForwardingReceipt::issue(&relay1, &g1, &direct_resp, now + 1);
        let rcpt2 = ForwardingReceipt::issue(&relay2, &g2, &direct_resp, now + 2);
        let relayed = RelayedResponse {
            response: direct_resp,
            grants: vec![g1, g2],
            receipts: vec![rcpt1, rcpt2],
        };
        let verified = verify_response(&query, &r1_vk, &relayed, now)
            .map_err(|e| TestCaseError::fail(format!("relayed verify failed: {}", e.as_str())))?;
        prop_assert!(!verified.is_direct());
        prop_assert_eq!(verified.hop_count(), 2);
        prop_assert_eq!(verified.relays, vec![r1_vk, r2_vk]);
        prop_assert_eq!(verified.responder, resp_vk);

        // Asking the wrong first peer fails with NotTheAskedPeer.
        prop_assert_eq!(
            verify_response(&query, &r2_vk, &relayed, now),
            Err(ResponseError::NotTheAskedPeer)
        );

        // Missing a receipt fails with ReceiptCount.
        let mut short_receipts = relayed.clone();
        short_receipts.receipts.pop();
        prop_assert_eq!(
            verify_response(&query, &r1_vk, &short_receipts, now),
            Err(ResponseError::ReceiptCount)
        );

        // Corrupting receipt signature fails with BadReceiptSignature at index 1.
        let mut bad_rcpt_sig = relayed;
        bad_rcpt_sig.receipts[1].signature[0] ^= 0x01;
        prop_assert_eq!(
            verify_response(&query, &r1_vk, &bad_rcpt_sig, now),
            Err(ResponseError::BadReceiptSignature { index: 1 })
        );
    }
}
