//! Property-based tests for `id_sync::federation::slices::b17_query_grants` (Refs #10249).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, OriginQuery, QueryError, RelayGrant,
    RelayedResponse, ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use proptest::prelude::*;

fn signing_key(seed_byte: u8, salt: u8) -> SigningKey {
    let mut seed = [0u8; 32];
    seed[0] = seed_byte;
    seed[1] = salt;
    seed[31] = seed_byte ^ salt ^ 0xA5;
    SigningKey::from_bytes(&seed)
}

fn make_binding(scope: Vec<u8>, issued_at: u64, expires_at: u64, max_hops: u32) -> QueryBinding {
    QueryBinding {
        query_digest: [0x11; 32],
        scope,
        issued_at,
        expires_at,
        initial_max_hops: max_hops,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn origin_query_sign_verify_and_error_paths(
        origin_seed in any::<u8>(),
        nonce_byte in any::<u8>(),
        scope in prop::collection::vec(any::<u8>(), 1..16),
        issued_at in 10u64..10_000,
        ttl in 1u64..5_000,
        max_hops in 1u32..=HOP_CEILING,
    ) {
        let origin_key = signing_key(origin_seed, 1);
        let nonce = [nonce_byte; 16];
        let expires_at = issued_at.saturating_add(ttl);
        let binding = make_binding(scope, issued_at, expires_at, max_hops);

        let query = OriginQuery::sign(&origin_key, nonce, binding.clone());
        prop_assert_eq!(query.verify(issued_at), Ok(()));
        prop_assert_eq!(query.verify(expires_at), Err(QueryError::Expired));
        prop_assert!(!QueryError::Expired.as_str().is_empty());

        // Corrupted request_id -> RequestIdMismatch.
        let mut bad_id = query.clone();
        bad_id.request_id.0[0] ^= 0x01;
        prop_assert_eq!(bad_id.verify(issued_at), Err(QueryError::RequestIdMismatch));

        // Corrupted signature -> BadSignature.
        let mut bad_sig = query.clone();
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(bad_sig.verify(issued_at), Err(QueryError::BadSignature));

        // Out-of-range hop bounds fail closed.
        let zero_hops = OriginQuery::sign(
            &origin_key,
            nonce,
            make_binding(binding.scope.clone(), issued_at, expires_at, 0),
        );
        prop_assert_eq!(zero_hops.verify(issued_at), Err(QueryError::HopBound));

        let over_hops = OriginQuery::sign(
            &origin_key,
            nonce,
            make_binding(binding.scope, issued_at, expires_at, HOP_CEILING + 1),
        );
        prop_assert_eq!(over_hops.verify(issued_at), Err(QueryError::HopBound));
    }

    #[test]
    fn relay_grant_chain_verify_and_monotonic_bounds(
        base_seed in any::<u8>(),
        issued_at in 100u64..10_000,
        ttl in 20u64..5_000,
        max_hops in 2u32..=HOP_CEILING,
    ) {
        let origin_key = signing_key(base_seed, 10);
        let expires_at = issued_at.saturating_add(ttl);
        let binding = make_binding(b"scope-a".to_vec(), issued_at, expires_at, max_hops);
        let query = OriginQuery::sign(&origin_key, [7u8; 16], binding);

        let chain_len = (max_hops - 1) as usize;
        let peers: Vec<SigningKey> = (0..=chain_len)
            .map(|i| signing_key(base_seed.wrapping_add(i as u8), 20 + i as u8))
            .collect();

        let mut grants = Vec::with_capacity(chain_len);
        for i in 0..chain_len {
            let grant_exp = expires_at.saturating_sub(i as u64);
            let child = peers[i + 1].verifying_key().to_bytes();
            let g = RelayGrant::issue(&peers[i], &query, grants.last(), child, grant_exp);
            grants.push(g);
        }

        let path = verify_chain(&query, &grants, issued_at).unwrap();
        prop_assert_eq!(path.depth(), chain_len);
        prop_assert_eq!(path.remaining_hops, 0);
        prop_assert!(!path.can_forward());
        prop_assert_eq!(path.holder, Some(peers[chain_len].verifying_key().to_bytes()));
        for p in &peers[..chain_len] {
            prop_assert!(path.visits(&p.verifying_key().to_bytes()));
        }

        // Adding one more hop beyond max_hops fails with HopBoundExceeded.
        let extra_child = signing_key(base_seed, 99).verifying_key().to_bytes();
        let mut over_grants = grants.clone();
        over_grants.push(RelayGrant::issue(
            &peers[chain_len],
            &query,
            grants.last(),
            extra_child,
            expires_at.saturating_sub(chain_len as u64),
        ));
        let err = verify_chain(&query, &over_grants, issued_at).unwrap_err();
        prop_assert_eq!(err, ChainError::HopBoundExceeded { index: chain_len });
        prop_assert_eq!(err.grant_index(), Some(chain_len));
        prop_assert!(!err.as_str().is_empty());

        // Widening grant expiry beyond query expiry fails with ExpiryWidened.
        let widened = RelayGrant::issue(
            &peers[0],
            &query,
            None,
            peers[1].verifying_key().to_bytes(),
            expires_at.saturating_add(1),
        );
        prop_assert_eq!(
            verify_chain(&query, &[widened], issued_at),
            Err(ChainError::ExpiryWidened { index: 0 })
        );

        // Tampering with signature fails with BadSignature.
        let mut bad_sig_grants = grants;
        bad_sig_grants[0].signature[0] ^= 0xFF;
        prop_assert_eq!(
            verify_chain(&query, &bad_sig_grants, issued_at),
            Err(ChainError::BadSignature { index: 0 })
        );
    }

    #[test]
    fn relayed_response_direct_and_multi_hop_verify_and_tamper_rejection(
        base_seed in any::<u8>(),
        issued_at in 100u64..10_000,
        ttl in 10u64..5_000,
        result_bytes in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let origin_key = signing_key(base_seed, 1);
        let relay_key = signing_key(base_seed, 2);
        let responder_key = signing_key(base_seed, 3);
        let other_key = signing_key(base_seed, 4);

        let relay_pk = relay_key.verifying_key().to_bytes();
        let responder_pk = responder_key.verifying_key().to_bytes();
        let other_pk = other_key.verifying_key().to_bytes();

        let expires_at = issued_at.saturating_add(ttl);
        let scope = b"scope-resp".to_vec();
        let query = OriginQuery::sign(
            &origin_key,
            [9u8; 16],
            make_binding(scope.clone(), issued_at, expires_at, 3),
        );

        let mut response = SignedResponse {
            request_id: query.request_id,
            responder_id: responder_pk,
            scope: scope.clone(),
            policy_digest: [0x22; 32],
            completeness: Completeness::Complete,
            results: vec![result_bytes],
            generated_at: issued_at,
            signature: [0; 64],
        };
        response.sign(&responder_key);
        prop_assert!(Completeness::Complete.is_complete());
        prop_assert!(!Completeness::Complete.as_str().is_empty());

        // Direct response (0 grants, 0 receipts).
        let direct = RelayedResponse {
            response: response.clone(),
            grants: vec![],
            receipts: vec![],
        };
        let verified_direct = verify_response(&query, &responder_pk, &direct, issued_at).unwrap();
        prop_assert!(verified_direct.is_direct());
        prop_assert_eq!(verified_direct.hop_count(), 0);
        prop_assert_eq!(verified_direct.responder, responder_pk);

        // Relayed response (1 grant, 1 receipt).
        let grant = RelayGrant::issue(&relay_key, &query, None, responder_pk, expires_at);
        let receipt = ForwardingReceipt::issue(&relay_key, &grant, &response, issued_at);
        let relayed = RelayedResponse {
            response: response.clone(),
            grants: vec![grant.clone()],
            receipts: vec![receipt.clone()],
        };
        let verified_relayed = verify_response(&query, &relay_pk, &relayed, issued_at).unwrap();
        prop_assert!(!verified_relayed.is_direct());
        prop_assert_eq!(verified_relayed.hop_count(), 1);
        prop_assert_eq!(verified_relayed.relays, vec![relay_pk]);

        // Asked wrong peer -> NotTheAskedPeer.
        prop_assert_eq!(
            verify_response(&query, &other_pk, &relayed, issued_at),
            Err(ResponseError::NotTheAskedPeer)
        );

        // Missing receipt -> ReceiptCount.
        let missing_rcpt = RelayedResponse {
            response: response.clone(),
            grants: vec![grant],
            receipts: vec![],
        };
        prop_assert_eq!(
            verify_response(&query, &relay_pk, &missing_rcpt, issued_at),
            Err(ResponseError::ReceiptCount)
        );

        // Tampered receipt signature -> BadReceiptSignature.
        let mut bad_rcpt = relayed;
        bad_rcpt.receipts[0].signature[0] ^= 0x01;
        let err = verify_response(&query, &relay_pk, &bad_rcpt, issued_at).unwrap_err();
        prop_assert_eq!(err, ResponseError::BadReceiptSignature { index: 0 });
        prop_assert!(!err.as_str().is_empty());

        // Tampered scope -> ScopeMismatch.
        let mut bad_scope = direct;
        bad_scope.response.scope.push(0x99);
        bad_scope.response.sign(&responder_key);
        prop_assert_eq!(
            verify_response(&query, &responder_pk, &bad_scope, issued_at),
            Err(ResponseError::ScopeMismatch)
        );
    }
}
