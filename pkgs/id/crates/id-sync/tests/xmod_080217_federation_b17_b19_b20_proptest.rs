//! Property-based tests for federation slices B17 (`b17_query_grants`),
//! B19 (`b19_signed_receipt`), and B20 (`b20_request_identity`).
//!
//! Covers signed query/grant chain verification, signed receipt canonical
//! encode/decode and presence challenge verification, and `DedupLedger`
//! request-identity/replay/conflict/expiry invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b17_query_grants::{
    OriginQuery, RelayGrant, verify_chain,
};
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Holding, InventoryObservation, Issuer, ReceiptContext, ReceiptError, ReceiptLedger,
    SignedReceipt, check_presence, verify as verify_receipt,
};
use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use id_sync::federation::slices::b32_ingest_gate::payload_digest;
use proptest::prelude::*;

fn signing_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn b17_query_and_relay_grant_chain_invariants(
        origin_seed in any::<[u8; 32]>(),
        relay_a_seed in any::<[u8; 32]>(),
        relay_b_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..16),
        issued_at in 1_000u64..100_000u64,
        ttl in 10u64..5_000u64,
    ) {
        prop_assume!(origin_seed != relay_a_seed && relay_a_seed != relay_b_seed && origin_seed != relay_b_seed);

        let origin_sk = signing_key(origin_seed);
        let relay_a_sk = signing_key(relay_a_seed);
        let relay_b_sk = signing_key(relay_b_seed);

        let binding = QueryBinding {
            query_digest,
            scope,
            issued_at,
            expires_at: issued_at + ttl,
            initial_max_hops: 3,
        };
        let query = OriginQuery::sign(&origin_sk, nonce, binding);
        prop_assert!(query.verify(issued_at + 1).is_ok());
        prop_assert!(query.verify(issued_at + ttl).is_err());

        let g1 = RelayGrant::issue(
            &relay_a_sk,
            &query,
            None,
            relay_b_sk.verifying_key().to_bytes(),
            issued_at + ttl,
        );
        let path = verify_chain(&query, std::slice::from_ref(&g1), issued_at + 1).unwrap();
        prop_assert_eq!(path.holder, Some(relay_b_sk.verifying_key().to_bytes()));
        prop_assert!(path.visits(&relay_a_sk.verifying_key().to_bytes()));

        // Tampering grant signature fails closed.
        let mut bad_g1 = g1;
        bad_g1.signature[0] ^= 0xFF;
        prop_assert!(verify_chain(&query, &[bad_g1], issued_at + 1).is_err());
    }

    #[test]
    fn b19_signed_receipt_roundtrip_presence_and_holding(
        issuer_seed in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..64),
        now in 1_000u64..100_000u64,
    ) {
        let sk = signing_key(issuer_seed);
        let issuer = Issuer::new("issuer-b19", sk, policy_digest, 1_000);

        let mut registry = BindingRegistry::new();
        registry.bind("issuer-b19", issuer.verifying_key()).unwrap();

        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at: now,
            epoch: 1,
            valid_from: now,
            valid_until: now + 100,
        };
        let signed = issuer.verify_present(&content, challenge, "scope-b19", ctx).unwrap();
        let encoded = signed.encode();
        let decoded = SignedReceipt::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, signed.clone());

        let verified = verify_receipt(&registry, &signed, now + 1).unwrap();
        prop_assert_eq!(verified.assertion(), Assertion::VerifiedPresent);
        prop_assert!(check_presence(&verified.receipt.body, &content).is_ok());

        // Mutating content fails presence verification.
        let mut wrong_content = content.clone();
        wrong_content[0] ^= 0xFF;
        prop_assert!(check_presence(&verified.receipt.body, &wrong_content).is_err());

        // Ledger records once and rejects duplicate receipt_id.
        let mut ledger = ReceiptLedger::new();
        prop_assert!(ledger.record(verified.clone()).is_ok());
        prop_assert_eq!(ledger.len(), 1);
        prop_assert!(ledger.get(&receipt_id).is_some());

        // Holding::StoredUnverified never admits content, while verified receipt does.
        let unverified = Holding::StoredUnverified(InventoryObservation {
            payload_digest: payload_digest(&content),
            observed_at: now,
            location: "local-disk".to_owned(),
        });
        prop_assert!(!unverified.admits_content());
        // Production admits_content (b19:600) is true only for an Accepted
        // claim; this receipt is VerifiedPresent, so it does NOT admit.
        prop_assert!(!Holding::Receipt(Box::new(verified)).admits_content());

        // Unbounded retention fails closed.
        let bad_ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at: now,
            epoch: 1,
            valid_from: now,
            valid_until: now + 50,
        };
        prop_assert_eq!(
            issuer.retain_until(payload_digest(&content), "scope-b19", now + 1_001, bad_ctx),
            Err(ReceiptError::UnboundedRetention { cap: now + 1_000 })
        );
    }

    #[test]
    fn b20_request_identity_and_dedup_ledger_invariants(
        origin in any::<[u8; 32]>(),
        nonce_a in any::<[u8; 32]>(),
        nonce_b in any::<[u8; 32]>(),
        query_digest_a in any::<[u8; 32]>(),
        query_digest_b in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        issued_at in 1_000u64..100_000u64,
        ttl in 10u64..1_000u64,
    ) {
        prop_assume!(nonce_a != nonce_b && query_digest_a != query_digest_b);

        let binding_a = QueryBinding {
            query_digest: query_digest_a,
            scope: b"scope-20".to_vec(),
            issued_at,
            expires_at: issued_at + ttl,
            initial_max_hops: 4,
        };
        let binding_b = QueryBinding {
            query_digest: query_digest_b,
            scope: b"scope-20".to_vec(),
            issued_at,
            expires_at: issued_at + ttl,
            initial_max_hops: 4,
        };

        // Distinct nonces yield distinct RequestIds for identical query bindings.
        let id_a = RequestId::derive(&origin, &nonce_a, &binding_a);
        let id_b = RequestId::derive(&origin, &nonce_b, &binding_a);
        prop_assert_ne!(id_a, id_b);

        let ident_a = RequestIdentity::new(origin, nonce_a, binding_a);
        let replay_same_nonce = RequestIdentity::new(origin, nonce_a, binding_b);
        prop_assert!(ident_a.binding_is_valid());

        let mut ledger = DedupLedger::new(8, 30);
        prop_assert_eq!(ledger.observe(&ident_a, issued_at + 1), Classification::New);
        prop_assert_eq!(ledger.observe(&ident_a, issued_at + 1), Classification::DuplicateInFlight);
        prop_assert_eq!(ledger.observe(&replay_same_nonce, issued_at + 1), Classification::Replay);

        prop_assert!(ledger.complete(&ident_a, outcome).is_ok());
        prop_assert_eq!(ledger.observe(&ident_a, issued_at + 1), Classification::DuplicateCompleted);
        prop_assert_eq!(ledger.cached_outcome(&ident_a.id), Some(outcome));

        // Expired arrival never reruns, and pruning after grace clears the ledger.
        prop_assert_eq!(ledger.observe(&ident_a, issued_at + ttl), Classification::Expired);
        prop_assert_eq!(ledger.prune(issued_at + ttl + 30), 1);
        prop_assert!(ledger.is_empty());
    }
}
