//! Property-based tests for `id_sync::federation::slices::b17_query_grants`.
//!
//! Covers `OriginQuery` signing/verification, hop bound and expiry boundaries,
//! multi-hop `RelayGrant` chain verification, `remaining_hops` accounting,
//! expiry narrowing vs widening (`ExpiryWidened`), broken parent links, unauthorized
//! relays (`RelayNotGranted`), direct vs relayed `SignedResponse` verification,
//! and tamper rejection on responses and `ForwardingReceipt`s.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, OriginQuery, QueryError, RelayGrant,
    RelayedResponse, ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::{PeerKey, QueryBinding, RequestId};
use proptest::prelude::*;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pk(seed: u8) -> PeerKey {
    key(seed).verifying_key().to_bytes()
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
    /// OriginQuery verification accepts valid hop bounds (`1..=HOP_CEILING`) before
    /// expiry and rejects `0`, `> HOP_CEILING`, `now >= expires_at`, mismatched
    /// request IDs, and corrupted signatures.
    #[test]
    fn origin_query_boundaries_and_tamper_rejection(
        origin_seed in 1u8..=200u8,
        nonce in any::<[u8; 32]>(),
        q_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 0..32),
        expires_at in 10u64..10_000u64,
        valid_hops in 1u32..=HOP_CEILING,
        bad_hops_hi in (HOP_CEILING + 1)..=(HOP_CEILING + 100),
    ) {
        let sk = key(origin_seed);
        let q = OriginQuery::sign(
            &sk,
            nonce,
            make_binding(q_digest, scope.clone(), 0, expires_at, valid_hops),
        );

        // Strictly before expires_at passes; at or after expires_at fails.
        prop_assert_eq!(q.verify(expires_at - 1), Ok(()));
        prop_assert_eq!(q.verify(expires_at), Err(QueryError::Expired));
        prop_assert_eq!(q.verify(expires_at.saturating_add(1)), Err(QueryError::Expired));

        // Corrupting request_id yields RequestIdMismatch.
        let mut bad_id = q.clone();
        bad_id.request_id.0[0] ^= 0x01;
        prop_assert_eq!(bad_id.verify(expires_at - 1), Err(QueryError::RequestIdMismatch));

        // Corrupting signature yields BadSignature.
        let mut bad_sig = q.clone();
        bad_sig.signature[0] ^= 0x80;
        prop_assert_eq!(bad_sig.verify(expires_at - 1), Err(QueryError::BadSignature));

        // Zero hops or above HOP_CEILING yields HopBound.
        let q_zero = OriginQuery::sign(&sk, nonce, make_binding(q_digest, scope.clone(), 0, expires_at, 0));
        prop_assert_eq!(q_zero.verify(expires_at - 1), Err(QueryError::HopBound));

        let q_hi = OriginQuery::sign(&sk, nonce, make_binding(q_digest, scope, 0, expires_at, bad_hops_hi));
        prop_assert_eq!(q_hi.verify(expires_at - 1), Err(QueryError::HopBound));
    }

    /// Valid grant chains of length `0..max_hops` with monotonically non-increasing
    /// expiries verify cleanly, compute exact `remaining_hops`, and support full
    /// end-to-end `RelayedResponse` verification.
    #[test]
    fn valid_grant_chain_and_relayed_response_roundtrip(
        origin_seed in 1u8..50u8,
        relay_seeds in prop::collection::vec(51u8..200u8, 1..=(HOP_CEILING as usize)),
        responder_seed in 201u8..=250u8,
        scope in prop::collection::vec(any::<u8>(), 0..24),
        policy_digest in any::<[u8; 32]>(),
        completeness in arb_completeness(),
        results in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..16), 0..4),
        narrow_steps in prop::collection::vec(0u64..10u64, 1..=(HOP_CEILING as usize)),
    ) {
        let chain_len = relay_seeds.len().min(HOP_CEILING as usize - 1);
        let max_hops = (chain_len as u32) + 1;
        let base_expiry = 1_000u64;
        let now = 100u64;

        let q = OriginQuery::sign(
            &key(origin_seed),
            [origin_seed; 32],
            make_binding([0xAA; 32], scope.clone(), 10, base_expiry, max_hops),
        );

        let mut grants: Vec<RelayGrant> = Vec::with_capacity(chain_len);
        let mut cur_expiry = base_expiry;
        for i in 0..chain_len {
            let step = narrow_steps[i % narrow_steps.len()];
            cur_expiry = cur_expiry.saturating_sub(step).max(now + 1);
            let child = if i + 1 < chain_len {
                pk(relay_seeds[i + 1])
            } else {
                pk(responder_seed)
            };
            let parent = grants.last();
            let g = RelayGrant::issue(&key(relay_seeds[i]), &q, parent, child, cur_expiry);
            grants.push(g);
        }

        let path = verify_chain(&q, &grants, now).unwrap();
        prop_assert_eq!(path.relays.len(), chain_len);
        prop_assert_eq!(path.remaining_hops, max_hops - (chain_len as u32) - 1);
        if chain_len == 0 {
            prop_assert_eq!(path.holder, None);
        } else {
            prop_assert_eq!(path.holder, Some(pk(responder_seed)));
            for &seed in &relay_seeds[..chain_len] {
                prop_assert!(path.visits(&pk(seed)));
            }
        }

        // Build responder's SignedResponse.
        let actual_responder_seed = if chain_len == 0 {
            relay_seeds[0]
        } else {
            responder_seed
        };
        let asked = pk(relay_seeds[0]);
        let mut response = SignedResponse {
            request_id: q.request_id,
            responder_id: pk(actual_responder_seed),
            scope,
            policy_digest,
            completeness,
            results,
            generated_at: now,
            signature: [0; 64],
        };
        response.sign(&key(actual_responder_seed));

        let receipts: Vec<ForwardingReceipt> = grants
            .iter()
            .enumerate()
            .map(|(i, g)| ForwardingReceipt::issue(&key(relay_seeds[i]), g, &response, now))
            .collect();

        let relayed = RelayedResponse {
            response: response.clone(),
            grants: grants.clone(),
            receipts: receipts.clone(),
        };

        let verified = verify_response(&q, &asked, &relayed, now).unwrap();
        prop_assert_eq!(verified.responder, response.responder_id);
        prop_assert_eq!(verified.relays, path.relays);
        prop_assert_eq!(verified.response_digest, response.digest());

        // Tampering with response scope fails with ScopeMismatch.
        let mut bad_scope = relayed.clone();
        bad_scope.response.scope.push(0xFF);
        prop_assert_eq!(
            verify_response(&q, &asked, &bad_scope, now),
            Err(ResponseError::ScopeMismatch)
        );

        // Tampering with response request_id fails with WrongRequest.
        let mut bad_req = relayed.clone();
        bad_req.response.request_id = RequestId([0xFF; 32]);
        if bad_req.response.request_id != q.request_id {
            prop_assert_eq!(
                verify_response(&q, &asked, &bad_req, now),
                Err(ResponseError::WrongRequest)
            );
        }

        // Tampering with response signature fails with BadResponderSignature.
        let mut bad_sig = relayed.clone();
        bad_sig.response.signature[0] ^= 0x01;
        prop_assert_eq!(
            verify_response(&q, &asked, &bad_sig, now),
            Err(ResponseError::BadResponderSignature)
        );

        // Dropping a receipt when grants are non-empty fails with ReceiptCount.
        if !relayed.receipts.is_empty() {
            let mut missing_rcpt = relayed.clone();
            missing_rcpt.receipts.pop();
            prop_assert_eq!(
                verify_response(&q, &asked, &missing_rcpt, now),
                Err(ResponseError::ReceiptCount)
            );

            // Corrupting receipt signature fails with BadReceiptSignature { index: 0 }.
            let mut bad_rcpt_sig = relayed;
            bad_rcpt_sig.receipts[0].signature[0] ^= 0x01;
            prop_assert_eq!(
                verify_response(&q, &asked, &bad_rcpt_sig, now),
                Err(ResponseError::BadReceiptSignature { index: 0 })
            );
        }
    }

    /// Grant chain verification rejects expiry widening, hop-bound overflow,
    /// broken parent digest links, and unauthorized relay signers.
    #[test]
    fn grant_chain_rejects_widening_hop_overflow_and_broken_links(
        widen_delta in 1u64..500u64,
        max_hops in 2u32..=4u32,
    ) {
        let now = 100u64;
        let q_expiry = 1_000u64;
        let q = OriginQuery::sign(
            &key(1),
            [1; 32],
            make_binding([2; 32], b"s".to_vec(), 0, q_expiry, max_hops),
        );

        // Expiry widened past origin query.
        let widened = RelayGrant::issue(&key(10), &q, None, pk(11), q_expiry + widen_delta);
        prop_assert_eq!(
            verify_chain(&q, &[widened], now),
            Err(ChainError::ExpiryWidened { index: 0 })
        );

        // Build valid first grant, then test second grant errors.
        let g0 = RelayGrant::issue(&key(10), &q, None, pk(11), q_expiry - 10);

        // Unauthorized relay signs second grant (key 12 instead of granted child 11).
        let unauth = RelayGrant::issue(&key(12), &q, Some(&g0), pk(13), q_expiry - 20);
        prop_assert_eq!(
            verify_chain(&q, &[g0.clone(), unauth], now),
            Err(ChainError::RelayNotGranted { index: 1 })
        );

        // Broken parent digest link.
        let mut broken = RelayGrant::issue(&key(11), &q, Some(&g0), pk(13), q_expiry - 20);
        broken.parent_grant_digest = Some([0xFF; 32]);
        broken.sign(&key(11));
        prop_assert_eq!(
            verify_chain(&q, &[g0.clone(), broken], now),
            Err(ChainError::BrokenLink { index: 1 })
        );

        // Exceeding max_hops: chain of length `max_hops` has last grant at hop_index == max_hops.
        let mut chain = vec![g0];
        for h in 1..max_hops {
            let signer_seed = 10 + (h as u8);
            let child_seed = 11 + (h as u8);
            let next = RelayGrant::issue(
                &key(signer_seed),
                &q,
                chain.last(),
                pk(child_seed),
                q_expiry - 10 - u64::from(h),
            );
            chain.push(next);
        }
        prop_assert_eq!(
            verify_chain(&q, &chain, now),
            Err(ChainError::HopBoundExceeded {
                index: (max_hops as usize) - 1,
            })
        );
    }
}
