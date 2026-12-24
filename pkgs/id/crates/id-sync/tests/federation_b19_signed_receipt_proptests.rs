//! Property-based tests for B19 signed receipts (`src/federation/slices/b19_signed_receipt.rs`).
//!
//! Covers `SignedReceipt::encode`/`decode` round-trips across all three assertion
//! kinds, wire-format rejection of unknown assertion tags/truncation/trailing bytes,
//! `presence_response`/`check_presence` binding, `Issuer` retention & validity window
//! enforcement, `verify` time-window/signature checks, `Holding::admits_content`,
//! and `ReceiptLedger` duplicate-ID rejection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b05_signer_binding.rs"]
#[allow(dead_code)]
mod b05_signer_binding;

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
#[allow(dead_code)]
mod b32_ingest_gate;

#[path = "../src/federation/slices/b19_signed_receipt.rs"]
mod b19;

use b05_signer_binding::BindingRegistry;
use b19::{
    Assertion, Holding, InventoryObservation, Issuer, RECEIPT_DOMAIN, ReceiptBody, ReceiptClaim,
    ReceiptContext, ReceiptError, ReceiptLedger, SignedReceipt, check_presence, presence_response,
    verify,
};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

fn claim_strategy() -> impl Strategy<Value = ReceiptClaim> {
    prop_oneof![
        Just(ReceiptClaim::Accepted),
        any::<u64>().prop_map(|until| ReceiptClaim::RetainedUntil { until }),
        (any::<[u8; 32]>(), any::<[u8; 32]>())
            .prop_map(|(challenge, response)| ReceiptClaim::VerifiedPresent { challenge, response }),
    ]
}

proptest! {
    #[test]
    fn signed_receipt_encode_decode_roundtrip(
        receipt_id in any::<[u8; 32]>(),
        claim in claim_strategy(),
        payload_digest in any::<[u8; 32]>(),
        signer in "[a-z0-9._:-]{1,32}",
        signer_key in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        scope in "[a-z0-9._:/-]{1,32}",
        issued_at in any::<u64>(),
        epoch in any::<u64>(),
        policy_digest in any::<[u8; 32]>(),
        valid_from in any::<u64>(),
        valid_until in any::<u64>(),
        signature in any::<[u8; 64]>(),
    ) {
        let receipt = SignedReceipt {
            body: ReceiptBody {
                receipt_id,
                claim,
                payload_digest,
                signer,
                signer_key,
                recipient_key,
                scope,
                issued_at,
                epoch,
                policy_digest,
                valid_from,
                valid_until,
            },
            signature,
        };
        let wire = receipt.encode();
        let decoded = SignedReceipt::decode(&wire).unwrap();
        prop_assert_eq!(decoded, receipt);
    }

    #[test]
    fn signed_receipt_decode_rejects_unknown_tag_truncation_and_trailing(
        receipt_id in any::<[u8; 32]>(),
        unknown_tag in 4u8..=u8::MAX,
        trailing in proptest::collection::vec(any::<u8>(), 1..16),
    ) {
        let base = SignedReceipt {
            body: ReceiptBody {
                receipt_id,
                claim: ReceiptClaim::Accepted,
                payload_digest: [0x11; 32],
                signer: "node-a".to_owned(),
                signer_key: [0x22; 32],
                recipient_key: [0x33; 32],
                scope: "world/alpha".to_owned(),
                issued_at: 100,
                epoch: 1,
                policy_digest: [0x44; 32],
                valid_from: 100,
                valid_until: 200,
            },
            signature: [0x55; 64],
        };
        let wire = base.encode();

        // Unknown assertion tag right after RECEIPT_DOMAIN + receipt_id (32 bytes).
        let mut bad_tag = wire.clone();
        bad_tag[RECEIPT_DOMAIN.len() + 32] = unknown_tag;
        prop_assert_eq!(
            SignedReceipt::decode(&bad_tag),
            Err(ReceiptError::UnknownAssertion(unknown_tag))
        );

        // Truncated wire is Malformed.
        prop_assert_eq!(
            SignedReceipt::decode(&wire[..wire.len() - 1]),
            Err(ReceiptError::Malformed)
        );

        // Trailing bytes are Malformed.
        let mut with_trailing = wire;
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(
            SignedReceipt::decode(&with_trailing),
            Err(ReceiptError::Malformed)
        );
    }

    #[test]
    fn verify_present_and_check_presence_bind_content_and_challenge(
        issuer_seed in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in proptest::collection::vec(any::<u8>(), 1..128),
        extra_byte in any::<u8>(),
        t0 in 10u64..100_000,
        window in 1u64..10_000,
    ) {
        let sk = SigningKey::from_bytes(&issuer_seed);
        let issuer = Issuer::new("issuer-1", sk, policy_digest, 86_400);
        let mut registry = BindingRegistry::new();
        registry.bind("issuer-1", issuer.verifying_key()).unwrap();

        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at: t0,
            epoch: 1,
            valid_from: t0,
            valid_until: t0 + window,
        };
        let receipt = issuer.verify_present(&content, challenge, "world/s", ctx).unwrap();
        prop_assert_eq!(receipt.body.claim.assertion(), Assertion::VerifiedPresent);
        prop_assert_eq!(check_presence(&receipt.body, &content), Ok(()));
        prop_assert_eq!(
            presence_response(&challenge, &content),
            presence_response(&challenge, &content)
        );

        // Mutated content fails presence check.
        let mut altered = content.clone();
        altered.push(extra_byte);
        prop_assert_eq!(
            check_presence(&receipt.body, &altered),
            Err(ReceiptError::PresenceMismatch)
        );

        // Verification succeeds inside [valid_from, valid_until], fails outside.
        let verified = verify(&registry, &receipt, t0).unwrap();
        prop_assert_eq!(verified.assertion(), Assertion::VerifiedPresent);
        prop_assert_eq!(verify(&registry, &receipt, t0 - 1), Err(ReceiptError::NotYetValid));
        prop_assert_eq!(verify(&registry, &receipt, t0 + window + 1), Err(ReceiptError::Expired));

        // Tampered signature fails with BadSignature.
        let mut bad = receipt.clone();
        bad.signature[0] ^= 0x01;
        prop_assert_eq!(verify(&registry, &bad, t0), Err(ReceiptError::BadSignature));

        // Ledger records once and refuses duplicate receipt_id.
        let mut ledger = ReceiptLedger::new();
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.record(verified.clone()), Ok(()));
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.get(&receipt_id), Some(&verified));
        prop_assert_eq!(
            ledger.record(verified),
            Err(ReceiptError::DuplicateId(receipt_id))
        );
        prop_assert_eq!(ledger.len(), 1);
    }

    #[test]
    fn retain_until_enforces_interval_and_policy_cap(
        issuer_seed in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        issued_at in 10u64..100_000,
        max_retention in 10u64..10_000,
        over_by in 1u64..1_000,
    ) {
        let sk = SigningKey::from_bytes(&issuer_seed);
        let issuer = Issuer::new("issuer-ret", sk, [0x99; 32], max_retention);
        let ctx = ReceiptContext {
            receipt_id,
            recipient_key: [0x11; 32],
            issued_at,
            epoch: 1,
            valid_from: issued_at,
            valid_until: issued_at + max_retention,
        };

        // Retention <= issued_at -> InvalidInterval.
        prop_assert_eq!(
            issuer.retain_until(payload_digest, "scope", issued_at, ctx),
            Err(ReceiptError::InvalidInterval)
        );

        // Retention past issued_at + max_retention -> UnboundedRetention.
        let cap = issued_at.saturating_add(max_retention);
        prop_assert_eq!(
            issuer.retain_until(payload_digest, "scope", cap.saturating_add(over_by), ctx),
            Err(ReceiptError::UnboundedRetention { cap })
        );

        // Retention exactly at cap succeeds, and check_presence rejects non-VerifiedPresent.
        let ok_receipt = issuer.retain_until(payload_digest, "scope", cap, ctx).unwrap();
        prop_assert_eq!(ok_receipt.body.claim.assertion(), Assertion::RetainedUntil);
        prop_assert_eq!(
            check_presence(&ok_receipt.body, b"anything"),
            Err(ReceiptError::PresenceMismatch)
        );

        // StoredUnverified holding never admits content.
        let holding = Holding::StoredUnverified(InventoryObservation {
            payload_digest,
            observed_at: issued_at,
            location: "local-disk".to_owned(),
        });
        prop_assert!(!holding.admits_content());
    }
}
