#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, MAX_RETENTION_SECS, PrivacyPolicy, Query, ScopePolicy, release,
};
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Issuer, ReceiptContext, ReceiptLedger, SignedReceipt, check_presence,
    presence_response,
};
use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn request_identity_flows_into_b18_privacy_release_and_dedup_ledger(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        recipient in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..=16),
        terms in prop::collection::vec(any::<u8>(), 1..=32),
        now in 1_000u64..100_000,
        retention in 1u64..=MAX_RETENTION_SECS,
    ) {
        let binding = QueryBinding {
            query_digest,
            scope: scope.clone(),
            issued_at: now,
            expires_at: now + 300,
            initial_max_hops: 3,
        };
        let identity = RequestIdentity::new(origin, nonce, binding);
        prop_assert!(identity.binding_is_valid());
        prop_assert_eq!(
            identity.id,
            RequestId::derive(&origin, &nonce, &identity.binding)
        );

        let mut ledger = DedupLedger::new(16, 60);
        prop_assert_eq!(ledger.observe(&identity, now), Classification::New);
        prop_assert_eq!(ledger.len(), 1);

        let mut recipients = BTreeSet::new();
        recipients.insert(recipient);
        let mut fields = BTreeSet::new();
        fields.insert(Field::Terms);
        fields.insert(Field::Scope);
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients,
                fields,
                retention_secs: retention,
                relay: false,
                decision: Decision::Mitigated,
            }),
        );
        let policy = PrivacyPolicy::new(scopes).unwrap();
        let query = Query {
            request_id: identity.id,
            origin,
            scope,
            terms,
            limit: Some(10),
            expires_at: now + 300,
        };
        let rel = release(&policy, &query, &[recipient], now).unwrap();
        prop_assert!(rel.recipients().contains(&recipient));
        prop_assert_eq!(rel.recipients().len(), 1);

        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);
    }

    #[test]
    fn b18_local_only_scope_never_releases_to_any_peer(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let mut scopes = BTreeMap::new();
        scopes.insert(scope.clone(), ScopePolicy::LocalOnly);
        let policy = PrivacyPolicy::new(scopes).unwrap();

        let binding = QueryBinding {
            query_digest,
            scope: scope.clone(),
            issued_at: 1_000,
            expires_at: 2_000,
            initial_max_hops: 2,
        };
        let identity = RequestIdentity::new(origin, nonce, binding);
        let query = Query {
            request_id: identity.id,
            origin,
            scope,
            terms: b"secret-term".to_vec(),
            limit: None,
            expires_at: 2_000,
        };
        let rel = release(&policy, &query, &[origin], 1_500).unwrap();
        prop_assert!(rel.recipients().is_empty());
    }

    #[test]
    fn b19_signed_receipt_encode_decode_and_presence_challenge_verify(
        issuer_seed in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..=128),
        issued_at in 1_000u64..50_000,
    ) {
        let key = SigningKey::from_bytes(&issuer_seed);
        let issuer = Issuer::new("node-1", key, policy_digest, 10_000);
        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at,
            epoch: 1,
            valid_from: issued_at,
            valid_until: issued_at + 1_000,
        };
        let signed = issuer
            .verify_present(&content, challenge, "world.store", ctx)
            .unwrap();
        prop_assert_eq!(signed.body.claim.assertion(), Assertion::VerifiedPresent);
        prop_assert!(check_presence(&signed.body, &content).is_ok());

        let expected_resp = presence_response(&challenge, &content);
        let wire = signed.encode();
        let decoded = SignedReceipt::decode(&wire).unwrap();
        prop_assert_eq!(decoded.clone(), signed);
        match decoded.body.claim {
            id_sync::federation::slices::b19_signed_receipt::ReceiptClaim::VerifiedPresent {
                response,
                ..
            } => prop_assert_eq!(response, expected_resp),
            _ => prop_assert!(false, "expected VerifiedPresent claim"),
        }

        let ledger = ReceiptLedger::new();
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.len(), 0);
    }

    #[test]
    fn b20_tampered_request_id_fails_binding_check(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        flip_byte in 0usize..32,
    ) {
        let binding = QueryBinding {
            query_digest,
            scope: b"world.search".to_vec(),
            issued_at: 5_000,
            expires_at: 6_000,
            initial_max_hops: 4,
        };
        let mut identity = RequestIdentity::new(origin, nonce, binding);
        prop_assert!(identity.binding_is_valid());
        identity.id.0[flip_byte] ^= 0x01;
        prop_assert!(!identity.binding_is_valid());
    }
}
