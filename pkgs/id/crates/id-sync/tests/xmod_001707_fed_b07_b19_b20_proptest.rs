//! Cross-module property-based tests coupling:
//! - `id_sync::federation::slices::b07_conflict_report`
//! - `id_sync::federation::slices::b19_signed_receipt`
//! - `id_sync::federation::slices::b20_request_identity`
//!
//! Verifies end-to-end coupling of `b07::VersionHeader` + `ConflictStore`
//! admissions into `b19::Issuer` signed receipts (`Accepted`, `RetainedUntil`,
//! `VerifiedPresent`, and `Holding::StoredUnverified` non-admission), and into
//! `b20::DedupLedger` request identity / deterministic conflict-report outcome
//! caching and binding-conflict rejection.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, IngestOutcome, RetentionPolicy, VersionHeader, policy_digest,
};
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Holding, InventoryObservation, Issuer, ReceiptContext, ReceiptError, ReceiptLedger,
    SignedReceipt, check_presence, verify,
};
use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, payload_digest, sign_envelope,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn signer_auth(seed: u8, identity: &str, scopes: &[&str]) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: signing_key(seed).verifying_key().to_bytes(),
        scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// A `b07::VersionHeader` admitted into `ConflictStore` can be issued an
    /// `Assertion::Accepted` `b19::SignedReceipt` bound to the store's
    /// `policy_digest`, round-trips through `SignedReceipt::encode`/`decode`,
    /// verifies under `b19::verify`, and records once in `ReceiptLedger`.
    #[test]
    fn b07_version_header_binds_b19_accepted_receipt_roundtrip_and_ledger(
        writer_seed in 1u8..=100,
        issuer_seed in 101u8..=200,
        object_id in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        body in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in 1_000u64..10_000,
    ) {
        let freshness = FreshnessWindow {
            max_age: 600,
            max_future_skew: 60,
        };
        let retention = RetentionPolicy { retain_for: 3600 };
        let auth = vec![signer_auth(writer_seed, "writer-1", &["fed/docs"])];

        let mut store = ConflictStore::new(auth.clone(), freshness, retention);
        let mut gate = IngestGate::new(auth, freshness);

        let header = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![],
            body,
        };
        let encoded_header = header.encode();
        prop_assert_eq!(VersionHeader::decode(&encoded_header), Some(header));

        let writer_key = signing_key(writer_seed);
        let env = sign_envelope(
            &writer_key,
            "writer-1",
            "fed/docs",
            &encoded_header,
            event_id,
            issued_at,
        );

        let store_res = store.ingest(IngressPath::Remote, &env, "peer-1", issued_at);
        prop_assert_eq!(store_res, Ok(IngestOutcome::Applied));

        let issuer_key = signing_key(issuer_seed);
        let issuer = Issuer::new("issuer-1", issuer_key, store.policy_digest(), 1_000);
        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at,
            epoch: 1,
            valid_from: issued_at,
            valid_until: issued_at + 500,
        };

        let (admission, receipt) = issuer
            .accept(&mut gate, IngressPath::Remote, &env, ctx)
            .expect("valid envelope issues Accepted receipt");
        prop_assert_eq!(admission.event_id, event_id);
        prop_assert_eq!(receipt.body.payload_digest, payload_digest(&encoded_header));
        prop_assert_eq!(receipt.body.policy_digest, store.policy_digest());

        let wire = receipt.encode();
        let decoded = SignedReceipt::decode(&wire).expect("SignedReceipt decodes");
        prop_assert_eq!(&decoded, &receipt);

        let mut registry = BindingRegistry::new();
        registry
            .bind("issuer-1", issuer.verifying_key())
            .expect("bind issuer");
        let verified = verify(&registry, &decoded, issued_at + 10).expect("receipt verifies");
        prop_assert_eq!(verified.assertion(), Assertion::Accepted);
        prop_assert!(Holding::Receipt(Box::new(verified.clone())).admits_content());

        let mut ledger = ReceiptLedger::new();
        prop_assert_eq!(ledger.record(verified.clone()), Ok(()));
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.get(&receipt_id), Some(&verified));
        // Idempotent re-record of the identical receipt is Ok (b19 record()).
        prop_assert!(ledger.record(verified).is_ok());
    }

    /// Two concurrent `b07::ConflictStore` writes produce a deterministic
    /// `Conflict(report_id)` that drives `b20::DedupLedger` completion caching,
    /// `DuplicateCompleted` re-observation, and post-expiry `prune`.
    #[test]
    fn b07_conflict_report_id_drives_b20_dedup_ledger_outcome_cache(
        writer_seed in 1u8..=100,
        object_id in any::<[u8; 32]>(),
        e1 in any::<[u8; 32]>(),
        e2 in any::<[u8; 32]>(),
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        now in 1_000u64..10_000,
    ) {
        prop_assume!(e1 != e2);
        let freshness = FreshnessWindow {
            max_age: 600,
            max_future_skew: 60,
        };
        let retention = RetentionPolicy { retain_for: 3600 };
        let auth = vec![signer_auth(writer_seed, "writer-div", &["fed/sync"])];
        let mut store = ConflictStore::new(auth, freshness, retention);
        let key = signing_key(writer_seed);

        let h1 = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![],
            body: b"branch-a".to_vec(),
        }
        .encode();
        let h2 = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![],
            body: b"branch-b".to_vec(),
        }
        .encode();

        let env1 = sign_envelope(&key, "writer-div", "fed/sync", &h1, e1, now);
        let env2 = sign_envelope(&key, "writer-div", "fed/sync", &h2, e2, now);

        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &env1, "peer-a", now),
            Ok(IngestOutcome::Applied)
        );
        let report_id = match store.ingest(IngressPath::Remote, &env2, "peer-b", now) {
            Ok(IngestOutcome::Conflict(id)) => id,
            other => {
                return Err(TestCaseError::fail(format!("expected Conflict(ReportId), got {other:?}")));
            }
        };
        prop_assert_eq!(store.open_report(&object_id), Some(report_id));

        let binding = QueryBinding {
            query_digest: object_id,
            scope: b"fed/sync".to_vec(),
            issued_at: now,
            expires_at: now + 100,
            initial_max_hops: 3,
        };
        let identity = RequestIdentity::new(origin, nonce, binding);
        prop_assert!(identity.binding_is_valid());

        let mut dedup = DedupLedger::new(16, 50);
        prop_assert_eq!(dedup.observe(&identity, now), Classification::New);
        prop_assert_eq!(
            dedup.observe(&identity, now + 1),
            Classification::DuplicateInFlight
        );
        prop_assert_eq!(dedup.complete(&identity, report_id), Ok(()));
        prop_assert_eq!(dedup.cached_outcome(&identity.id), Some(report_id));
        prop_assert_eq!(
            dedup.observe(&identity, now + 2),
            Classification::DuplicateCompleted
        );
        prop_assert_eq!(
            dedup.observe(&identity, now + 100),
            Classification::Expired
        );

        let pruned = dedup.prune(now + 150);
        prop_assert_eq!(pruned, 1);
        prop_assert!(dedup.is_empty());
    }

    /// `b19::Issuer::verify_present` binds `b07::VersionHeader` encoded bytes
    /// tightly to `check_presence`, `retain_until` enforces `max_retention`, and
    /// `Holding::StoredUnverified` never admits content.
    #[test]
    fn b19_presence_and_retention_cap_over_b07_encoded_version(
        issuer_seed in 1u8..=200,
        object_id in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        body in prop::collection::vec(any::<u8>(), 1..48),
        issued_at in 1_000u64..10_000,
        max_retention in 10u64..500,
    ) {
        let encoded = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![],
            body,
        }
        .encode();

        let issuer = Issuer::new("issuer-p", signing_key(issuer_seed), [7u8; 32], max_retention);
        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at,
            epoch: 2,
            valid_from: issued_at,
            valid_until: issued_at + 200,
        };

        let present = issuer
            .verify_present(&encoded, challenge, "fed/docs", ctx)
            .expect("verify_present succeeds");
        prop_assert_eq!(check_presence(&present.body, &encoded), Ok(()));

        let mut flipped = encoded.clone();
        flipped[0] ^= 0x01;
        prop_assert!(check_presence(&present.body, &flipped).is_err());

        // Retention cap enforcement.
        let over_cap = issued_at + max_retention + 1;
        prop_assert!(matches!(
            issuer.retain_until(payload_digest(&encoded), "fed/docs", over_cap, ctx),
            Err(ReceiptError::UnboundedRetention { .. })
        ), "expected UnboundedRetention");
        prop_assert!(matches!(
            issuer.retain_until(payload_digest(&encoded), "fed/docs", issued_at, ctx),
            Err(ReceiptError::InvalidInterval)
        ));
        let ok_retain = issuer
            .retain_until(payload_digest(&encoded), "fed/docs", issued_at + max_retention, ctx)
            .expect("within retention cap");
        prop_assert_eq!(ok_retain.body.claim.assertion(), Assertion::RetainedUntil);

        // StoredUnverified never admits content.
        let obs = Holding::StoredUnverified(InventoryObservation {
            payload_digest: payload_digest(&encoded),
            observed_at: issued_at,
            location: "disk-cache".to_owned(),
        });
        prop_assert!(!obs.admits_content());
    }

    /// `b07::policy_digest` is order-invariant across `SignerAuthorization`
    /// permutations, while `b20::RequestId::derive` detects any tampered
    /// `QueryBinding` as `Classification::BindingConflict`.
    #[test]
    fn b07_policy_digest_permutation_and_b20_binding_conflict(
        seed_a in 1u8..=90,
        seed_b in 91u8..=180,
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        q1 in any::<[u8; 32]>(),
        q2 in any::<[u8; 32]>(),
    ) {
        prop_assume!(q1 != q2);
        let freshness = FreshnessWindow {
            max_age: 300,
            max_future_skew: 30,
        };
        let retention = RetentionPolicy { retain_for: 1000 };
        let a = signer_auth(seed_a, "alice", &["s1"]);
        let b = signer_auth(seed_b, "bob", &["s2"]);
        prop_assert_eq!(
            policy_digest(&[a.clone(), b.clone()], freshness, retention),
            policy_digest(&[b, a], freshness, retention)
        );

        let binding1 = QueryBinding {
            query_digest: q1,
            scope: b"s1".to_vec(),
            issued_at: 100,
            expires_at: 500,
            initial_max_hops: 2,
        };
        let binding2 = QueryBinding {
            query_digest: q2,
            ..binding1.clone()
        };
        let id1 = RequestId::derive(&origin, &nonce, &binding1);
        let id2 = RequestId::derive(&origin, &nonce, &binding2);
        prop_assert_ne!(id1, id2);

        let mut tampered = RequestIdentity::new(origin, nonce, binding1);
        tampered.binding = binding2;
        prop_assert!(!tampered.binding_is_valid());

        let mut ledger = DedupLedger::new(8, 30);
        prop_assert_eq!(ledger.observe(&tampered, 200), Classification::BindingConflict);
    }
}
