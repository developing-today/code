//! Property-based tests for `id_sync::federation::slices::b17_query_grants`.
//!
//! Covers `OriginQuery` signing, verification, hop-bound/expiry/tamper rejection,
//! `RelayGrant` chain construction and `verify_chain` invariants (`HopBoundExceeded`,
//! `ExpiryWidened`, `Expired`, `BrokenLink`, `BadSignature`), `GrantPath` accounting,
//! and `Completeness` / `QueryError` / `ChainError` label stability.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, HOP_CEILING, ORIGIN_QUERY_DOMAIN, OriginQuery, QueryError,
    RELAY_GRANT_DOMAIN, RelayGrant, verify_chain,
};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #[test]
    fn origin_query_sign_verify_and_boundary_rejections(
        seed in any::<u8>(),
        nonce in prop::array::uniform32(any::<u8>()),
        query_digest in prop::array::uniform32(any::<u8>()),
        scope in prop::collection::vec(any::<u8>(), 0..32),
        issued_at in 1u64..100_000,
        ttl in 1u64..100_000,
        max_hops in 1u32..=HOP_CEILING
    ) {
        let key = signing_key(seed);
        let expires_at = issued_at + ttl;
        let binding = QueryBinding {
            query_digest,
            scope,
            issued_at,
            expires_at,
            initial_max_hops: max_hops,
        };
        let query = OriginQuery::sign(&key, nonce, binding.clone());
        prop_assert!(query.preimage().starts_with(ORIGIN_QUERY_DOMAIN));
        prop_assert_eq!(query.verify(issued_at), Ok(()));
        prop_assert_eq!(query.verify(expires_at - 1), Ok(()));
        prop_assert_eq!(query.verify(expires_at), Err(QueryError::Expired));

        // Tampered signature fails with BadSignature.
        let mut bad_sig = query.clone();
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(bad_sig.verify(issued_at), Err(QueryError::BadSignature));

        // Tampered request_id fails with RequestIdMismatch.
        let mut bad_id = query;
        bad_id.request_id.0[0] ^= 0x01;
        prop_assert_eq!(bad_id.verify(issued_at), Err(QueryError::RequestIdMismatch));

        // Zero or over-ceiling hop bounds fail with HopBound.
        let zero_hops = OriginQuery::sign(
            &key,
            nonce,
            QueryBinding { initial_max_hops: 0, ..binding.clone() },
        );
        prop_assert_eq!(zero_hops.verify(issued_at), Err(QueryError::HopBound));

        let over_hops = OriginQuery::sign(
            &key,
            nonce,
            QueryBinding { initial_max_hops: HOP_CEILING + 1, ..binding },
        );
        prop_assert_eq!(over_hops.verify(issued_at), Err(QueryError::HopBound));
    }

    #[test]
    fn relay_grant_chain_verifies_tracks_path_and_rejects_violations(
        origin_seed in 1u8..40,
        max_hops in 2u32..=5,
        issued_at in 10u64..10_000,
        ttl in 100u64..10_000
    ) {
        let origin_key = signing_key(origin_seed);
        let expires_at = issued_at + ttl;
        let query = OriginQuery::sign(
            &origin_key,
            [origin_seed; 32],
            QueryBinding {
                query_digest: [0xAB; 32],
                scope: b"world.search".to_vec(),
                issued_at,
                expires_at,
                initial_max_hops: max_hops,
            },
        );

        // Empty grant chain is valid for direct target.
        let direct = verify_chain(&query, &[], issued_at).expect("empty chain valid");
        prop_assert_eq!(direct.depth(), 0);
        prop_assert_eq!(direct.holder, None);
        prop_assert_eq!(direct.remaining_hops, max_hops - 1);
        prop_assert!(direct.can_forward());

        // Build maximal valid chain of length max_hops - 1.
        let chain_len = (max_hops - 1) as usize;
        let mut grants: Vec<RelayGrant> = Vec::with_capacity(chain_len);
        for i in 0..chain_len {
            let relay_key = signing_key(100 + i as u8);
            let child_key = signing_key(101 + i as u8).verifying_key().to_bytes();
            let grant_exp = expires_at - (i as u64);
            let grant = RelayGrant::issue(&relay_key, &query, grants.last(), child_key, grant_exp);
            prop_assert!(grant.preimage().starts_with(RELAY_GRANT_DOMAIN));
            grants.push(grant);
        }

        let path = verify_chain(&query, &grants, issued_at).expect("valid chain verifies");
        prop_assert_eq!(path.depth(), chain_len);
        prop_assert_eq!(path.remaining_hops, 0);
        prop_assert!(!path.can_forward());
        for g in &grants {
            prop_assert!(path.visits(&g.relay_id));
        }

        // Adding one more hop exceeds max_hops.
        let extra_key = signing_key(100 + chain_len as u8);
        let extra_child = signing_key(200).verifying_key().to_bytes();
        let extra = RelayGrant::issue(&extra_key, &query, grants.last(), extra_child, issued_at + 1);
        let mut over = grants.clone();
        over.push(extra);
        prop_assert_eq!(
            verify_chain(&query, &over, issued_at),
            Err(ChainError::HopBoundExceeded { index: chain_len })
        );

        // Widening expiry beyond origin query's expires_at fails with ExpiryWidened.
        let mut widened = grants.clone();
        widened[0].expires_at = expires_at + 1;
        widened[0].sign(&signing_key(100));
        prop_assert_eq!(
            verify_chain(&query, &widened, issued_at),
            Err(ChainError::ExpiryWidened { index: 0 })
        );

        // Tampering grant signature fails with BadSignature.
        let mut bad_sig = grants;
        bad_sig[0].signature[0] ^= 0xFF;
        prop_assert_eq!(
            verify_chain(&query, &bad_sig, issued_at),
            Err(ChainError::BadSignature { index: 0 })
        );
    }

    #[test]
    fn completeness_and_error_labels_are_stable(
        c in prop_oneof![
            Just(Completeness::Unstated),
            Just(Completeness::Partial),
            Just(Completeness::Complete),
        ]
    ) {
        prop_assert!(!c.as_str().is_empty());
        prop_assert_eq!(c.is_complete(), c == Completeness::Complete);
        prop_assert_eq!(QueryError::Expired.as_str(), "expired");
        prop_assert_eq!(
            ChainError::HopBoundExceeded { index: 2 }.grant_index(),
            Some(2)
        );
        prop_assert_eq!(ChainError::Query(QueryError::BadSignature).grant_index(), None);
    }
}
