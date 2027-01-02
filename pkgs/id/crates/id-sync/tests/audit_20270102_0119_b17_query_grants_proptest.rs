//! Property-based tests for federation slice `b17_query_grants`.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    Completeness, HOP_CEILING, ORIGIN_QUERY_DOMAIN, OriginQuery, QueryError, RECEIPT_DOMAIN,
    RELAY_GRANT_DOMAIN, RESPONSE_DOMAIN,
};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use proptest::prelude::*;

proptest! {
    #[test]
    fn origin_query_sign_and_verify_enforces_hop_and_expiry_bounds(
        secret in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in proptest::collection::vec(any::<u8>(), 0..32),
        issued_at in 0u64..10_000,
        delta in 1u64..10_000,
        hops in 0u32..16,
        now in 0u64..25_000,
    ) {
        let key = SigningKey::from_bytes(&secret);
        let expires_at = issued_at.saturating_add(delta);
        let binding = QueryBinding {
            query_digest,
            scope,
            issued_at,
            expires_at,
            initial_max_hops: hops,
        };
        let query = OriginQuery::sign(&key, nonce, binding);
        prop_assert!(query.preimage().starts_with(ORIGIN_QUERY_DOMAIN));
        prop_assert_eq!(query.digest(), query.digest());

        let got = query.verify(now);
        if hops == 0 || hops > HOP_CEILING {
            prop_assert_eq!(got, Err(QueryError::HopBound));
        } else if now >= expires_at {
            prop_assert_eq!(got, Err(QueryError::Expired));
        } else {
            prop_assert_eq!(got, Ok(()));
        }
    }

    #[test]
    fn origin_query_tampered_signature_fails_verification(
        secret in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        flip_idx in 0usize..64,
    ) {
        let key = SigningKey::from_bytes(&secret);
        let binding = QueryBinding {
            query_digest,
            scope: b"scope-a".to_vec(),
            issued_at: 10,
            expires_at: 100,
            initial_max_hops: 2,
        };
        let mut query = OriginQuery::sign(&key, nonce, binding);
        if let Some(byte) = query.signature.get_mut(flip_idx) {
            *byte ^= 0x01;
        }
        prop_assert_eq!(query.verify(20), Err(QueryError::BadSignature));
    }
}

#[test]
fn b17_domains_and_completeness_labels_are_stable() {
    assert_eq!(HOP_CEILING, 8);
    assert_eq!(ORIGIN_QUERY_DOMAIN, b"id-sync/b17-origin-query/v1");
    assert_eq!(RELAY_GRANT_DOMAIN, b"id-sync/b17-relay-grant/v1");
    assert_eq!(RESPONSE_DOMAIN, b"id-sync/b17-response/v1");
    assert_eq!(RECEIPT_DOMAIN, b"id-sync/b17-forwarding-receipt/v1");
    assert!(!Completeness::Unstated.is_complete());
    assert!(!Completeness::Partial.is_complete());
    assert!(Completeness::Complete.is_complete());
    assert_ne!(
        Completeness::Unstated.as_str(),
        Completeness::Partial.as_str()
    );
    assert_ne!(
        Completeness::Partial.as_str(),
        Completeness::Complete.as_str()
    );
}
