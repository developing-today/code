//! Property-based tests for `id_sync::federation::slices::b19_signed_receipt`.
//!
//! Covers `SignedReceipt` wire `encode`/`decode` round-trips for all three `Assertion`
//! kinds (`Accepted`, `RetainedUntil`, `VerifiedPresent`), unknown tag and trailing-byte
//! rejection, `verify` validity interval and signature checks, `Issuer::retain_until`
//! policy cap bounds, `check_presence` verification, `Holding::admits_content` invariant,
//! and `ReceiptLedger` idempotency vs duplicate-id conflict rejection.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Holding, InventoryObservation, Issuer, ReceiptContext, ReceiptError, ReceiptLedger,
    SignedReceipt, check_presence, verify,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, payload_digest, sign_envelope,
};
use proptest::prelude::*;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn vk(seed: u8) -> [u8; 32] {
    key(seed).verifying_key().to_bytes()
}

fn setup_issuer_and_registry(max_retention: u64) -> (Issuer, BindingRegistry, IngestGate) {
    let issuer = Issuer::new("node:issuer", key(11), [0x50; 32], max_retention);
    let mut reg = BindingRegistry::new();
    reg.bind("node:issuer", vk(11)).unwrap();

    let gate = IngestGate::new(
        vec![SignerAuthorization {
            identity: "node:producer".to_owned(),
            verifying_key: vk(22),
            scopes: BTreeSet::from(["sync/default".to_owned()]),
        }],
        FreshnessWindow {
            max_age: 1_000,
            max_future_skew: 1_000,
        },
    );
    (issuer, reg, gate)
}

proptest! {
    /// All three receipt kinds round-trip through wire `encode`/`decode`, verify inside
    /// `[valid_from, valid_until]`, fail outside, reject trailing bytes and unknown tags,
    /// and satisfy `Holding::admits_content()` (true only for `Accepted`).
    #[test]
    fn receipts_roundtrip_verify_and_holding_admits_only_accepted(
        // Production IngestGate rejects empty payloads as SemanticInvalid
        // (b32_ingest_gate.rs:371), so generate non-empty content.
        content in prop::collection::vec(any::<u8>(), 1..64),
        challenge in any::<[u8; 32]>(),
        issued_at in 100u64..2_000u64,
        span in 10u64..500u64,
        bad_tag in 4u8..=255u8,
    ) {
        let max_ret = 1_000u64;
        let (issuer, reg, mut gate) = setup_issuer_and_registry(max_ret);
        let valid_from = issued_at;
        let valid_until = issued_at + span;

        let ctx_acc = ReceiptContext {
            receipt_id: [1; 32],
            recipient_key: vk(33),
            issued_at,
            epoch: 1,
            valid_from,
            valid_until,
        };
        let env = sign_envelope(
            &key(22),
            "node:producer",
            "sync/default",
            &content,
            [0xAA; 32],
            issued_at,
        );
        let (_, r_acc) = issuer
            .accept(&mut gate, IngressPath::Remote, &env, ctx_acc)
            .unwrap();

        let mut ctx_ret = ctx_acc;
        ctx_ret.receipt_id = [2; 32];
        let r_ret = issuer
            .retain_until(
                payload_digest(&content),
                "sync/default",
                issued_at + max_ret,
                ctx_ret,
            )
            .unwrap();

        let mut ctx_pres = ctx_acc;
        ctx_pres.receipt_id = [3; 32];
        let r_pres = issuer
            .verify_present(&content, challenge, "sync/default", ctx_pres)
            .unwrap();

        for (receipt, expected_assertion, should_admit) in [
            (r_acc, Assertion::Accepted, true),
            (r_ret, Assertion::RetainedUntil, false),
            (r_pres.clone(), Assertion::VerifiedPresent, false),
        ] {
            let wire = receipt.encode();
            let decoded = SignedReceipt::decode(&wire).unwrap();
            prop_assert_eq!(&decoded, &receipt);

            // Trailing byte fails with Malformed.
            let mut trailing = wire.clone();
            trailing.push(0x00);
            prop_assert_eq!(SignedReceipt::decode(&trailing), Err(ReceiptError::Malformed));

            // Unknown assertion tag (offset = RECEIPT_DOMAIN.len() + 32) fails with UnknownAssertion.
            let tag_idx = id_sync::federation::slices::b19_signed_receipt::RECEIPT_DOMAIN.len() + 32;
            let mut with_bad_tag = wire;
            with_bad_tag[tag_idx] = bad_tag;
            prop_assert_eq!(
                SignedReceipt::decode(&with_bad_tag),
                Err(ReceiptError::UnknownAssertion(bad_tag))
            );

            // Verify succeeds at endpoints and fails outside [valid_from, valid_until].
            let verified = verify(&reg, &decoded, valid_from).unwrap();
            prop_assert_eq!(verified.assertion(), expected_assertion);
            prop_assert!(verify(&reg, &decoded, valid_until).is_ok());
            prop_assert_eq!(verify(&reg, &decoded, valid_from - 1), Err(ReceiptError::NotYetValid));
            prop_assert_eq!(verify(&reg, &decoded, valid_until + 1), Err(ReceiptError::Expired));

            // Corrupting signature fails with BadSignature.
            let mut bad_sig = decoded;
            bad_sig.signature[0] ^= 0x01;
            prop_assert_eq!(verify(&reg, &bad_sig, valid_from), Err(ReceiptError::BadSignature));

            // Holding::admits_content is true strictly for Accepted.
            let holding = Holding::Receipt(Box::new(verified));
            prop_assert_eq!(holding.admits_content(), should_admit);
        }

        // StoredUnverified never admits content.
        let unverified = Holding::StoredUnverified(InventoryObservation {
            payload_digest: payload_digest(&content),
            observed_at: issued_at,
            location: "disk/local".to_owned(),
        });
        prop_assert!(!unverified.admits_content());

        // Presence verification succeeds on exact content and fails on mutated content.
        prop_assert_eq!(check_presence(&r_pres.body, &content), Ok(()));
        let mut mutated = content;
        mutated.push(0x7F);
        prop_assert_eq!(check_presence(&r_pres.body, &mutated), Err(ReceiptError::PresenceMismatch));
    }

    /// `Issuer::retain_until` enforces `issued_at < until <= issued_at + max_retention`,
    /// and `ReceiptLedger` is idempotent for identical receipts while rejecting distinct
    /// receipts under an existing `ReceiptId`.
    #[test]
    fn retention_cap_bounds_and_ledger_duplicate_protection(
        issued_at in 100u64..1_000u64,
        max_ret in 10u64..500u64,
        over in 1u64..200u64,
        rid in any::<[u8; 32]>(),
    ) {
        let (issuer, reg, _) = setup_issuer_and_registry(max_ret);
        let ctx = ReceiptContext {
            receipt_id: rid,
            recipient_key: vk(33),
            issued_at,
            epoch: 1,
            valid_from: issued_at,
            valid_until: issued_at + 50,
        };
        let digest = payload_digest(b"hello");

        // until <= issued_at -> InvalidInterval.
        prop_assert_eq!(
            issuer.retain_until(digest, "sync/default", issued_at, ctx),
            Err(ReceiptError::InvalidInterval)
        );

        // until > issued_at + max_ret -> UnboundedRetention.
        let cap = issued_at.saturating_add(max_ret);
        prop_assert_eq!(
            issuer.retain_until(digest, "sync/default", cap + over, ctx),
            Err(ReceiptError::UnboundedRetention { cap })
        );

        // Exact cap succeeds and records idempotently in ReceiptLedger.
        let r1 = issuer.retain_until(digest, "sync/default", cap, ctx).unwrap();
        let v1 = verify(&reg, &r1, issued_at).unwrap();

        let mut ledger = ReceiptLedger::new();
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.record(v1.clone()), Ok(()));
        prop_assert_eq!(ledger.len(), 1);
        // Re-recording identical receipt is a no-op.
        prop_assert_eq!(ledger.record(v1), Ok(()));
        prop_assert_eq!(ledger.len(), 1);

        // Different receipt with same ReceiptId is refused with DuplicateId.
        let r2 = issuer
            .retain_until(payload_digest(b"other"), "sync/default", cap, ctx)
            .unwrap();
        let v2 = verify(&reg, &r2, issued_at).unwrap();
        prop_assert_eq!(ledger.record(v2), Err(ReceiptError::DuplicateId(rid)));
    }
}
