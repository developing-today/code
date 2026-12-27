#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::federation::slices::b19_signed_receipt`] (Run 125).
//!
//! Covers `Issuer::retain_until` policy-cap and interval enforcement,
//! `SignedReceipt::encode`/`decode` round-trip and malformed/unknown-tag
//! rejection, `verify` binding-before-signature ordering and validity-window
//! bounds, `Issuer::verify_present` / `check_presence` challenge binding,
//! `Holding::admits_content` isolation, and `ReceiptLedger` idempotency,
//! duplicate-id rejection, and point-in-time summaries.
//!
//! Refs #10250, #9110.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Holding, InventoryObservation, Issuer, RECEIPT_DOMAIN, ReceiptContext,
    ReceiptError, ReceiptLedger, SignedReceipt, check_presence, presence_response, verify,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn retain_until_wire_roundtrip_validity_window_and_cap_enforcement(
        signer_seed in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        scope in "[a-z0-9:/_-]{1,24}",
        issued_at in 100u64..10_000,
        max_retention in 10u64..2_000,
        valid_from in 10u64..5_000,
        valid_span in 0u64..2_000,
        epoch in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&signer_seed);
        let issuer = Issuer::new("node-alpha", key, policy_digest, max_retention);
        let valid_until = valid_from + valid_span;

        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at,
            epoch,
            valid_from,
            valid_until,
        };

        // Retention at or before issued_at fails InvalidInterval.
        prop_assert_eq!(
            issuer.retain_until(payload_digest, &scope, issued_at, ctx),
            Err(ReceiptError::InvalidInterval)
        );

        // Retention beyond policy cap fails UnboundedRetention with exact cap.
        let cap = issued_at.saturating_add(max_retention);
        prop_assert_eq!(
            issuer.retain_until(payload_digest, &scope, cap.saturating_add(1), ctx),
            Err(ReceiptError::UnboundedRetention { cap })
        );

        // Inverted validity interval fails InvalidInterval.
        let bad_ctx = ReceiptContext {
            valid_from: valid_until + 1,
            valid_until,
            ..ctx
        };
        prop_assert_eq!(
            issuer.retain_until(payload_digest, &scope, cap, bad_ctx),
            Err(ReceiptError::InvalidInterval)
        );

        // Valid retention receipt round-trips canonically on the wire.
        let receipt = issuer.retain_until(payload_digest, &scope, cap, ctx).unwrap();
        let wire = receipt.encode();
        prop_assert_eq!(SignedReceipt::decode(&wire), Ok(receipt.clone()));

        // Trailing byte is rejected as Malformed.
        let mut with_trailing = wire.clone();
        with_trailing.push(0x00);
        prop_assert_eq!(SignedReceipt::decode(&with_trailing), Err(ReceiptError::Malformed));

        // Unknown assertion tag byte (outside 1..=3) is rejected as UnknownAssertion.
        let tag_offset = RECEIPT_DOMAIN.len() + 32;
        let mut bad_tag = wire;
        bad_tag[tag_offset] = 4;
        prop_assert_eq!(
            SignedReceipt::decode(&bad_tag),
            Err(ReceiptError::UnknownAssertion(4))
        );

        // Unbound registry fails with Binding error before signature verification.
        let empty_registry = BindingRegistry::new();
        prop_assert!(matches!(
            verify(&empty_registry, &receipt, valid_from),
            Err(ReceiptError::Binding(_))
        ));

        // Bound registry enforces inclusive [valid_from, valid_until] bounds and signature.
        let mut registry = BindingRegistry::new();
        registry.bind("node-alpha", issuer.verifying_key()).unwrap();

        prop_assert_eq!(
            verify(&registry, &receipt, valid_from - 1),
            Err(ReceiptError::NotYetValid)
        );
        prop_assert_eq!(
            verify(&registry, &receipt, valid_until + 1),
            Err(ReceiptError::Expired)
        );

        let verified_start = verify(&registry, &receipt, valid_from).unwrap();
        let verified_end = verify(&registry, &receipt, valid_until).unwrap();
        prop_assert_eq!(verified_start.assertion(), Assertion::RetainedUntil);
        prop_assert_eq!(verified_end.assertion(), Assertion::RetainedUntil);
        prop_assert!(!Holding::Receipt(Box::new(verified_start)).admits_content());

        let mut tampered = receipt;
        tampered.signature[0] ^= 0x80;
        prop_assert_eq!(
            verify(&registry, &tampered, valid_from),
            Err(ReceiptError::BadSignature)
        );
    }

    #[test]
    fn verify_present_challenge_binding_and_ledger_idempotency(
        signer_seed in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 0..64),
        scope in "[a-z0-9/_-]{1,16}",
        valid_from in 10u64..5_000,
        span in 0u64..500,
        epoch in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&signer_seed);
        let issuer = Issuer::new("node-beta", key, policy_digest, 1_000);
        let valid_until = valid_from + span;

        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at: valid_from,
            epoch,
            valid_from,
            valid_until,
        };

        let receipt = issuer
            .verify_present(&content, challenge, &scope, ctx)
            .unwrap();
        prop_assert_eq!(SignedReceipt::decode(&receipt.encode()), Ok(receipt.clone()));
        prop_assert_eq!(check_presence(&receipt.body, &content), Ok(()));

        // Modifying content breaks presence verification and changes response digest.
        let mut alt_content = content.clone();
        alt_content.push(0xAA);
        prop_assert_eq!(
            check_presence(&receipt.body, &alt_content),
            Err(ReceiptError::PresenceMismatch)
        );
        prop_assert_ne!(
            presence_response(&challenge, &content),
            presence_response(&challenge, &alt_content)
        );

        let mut registry = BindingRegistry::new();
        registry.bind("node-beta", issuer.verifying_key()).unwrap();
        let verified = verify(&registry, &receipt, valid_from).unwrap();
        prop_assert_eq!(verified.assertion(), Assertion::VerifiedPresent);
        prop_assert!(!Holding::Receipt(Box::new(verified.clone())).admits_content());

        // StoredUnverified observations never admit content.
        let obs = Holding::StoredUnverified(InventoryObservation {
            payload_digest: receipt.body.payload_digest,
            observed_at: valid_from,
            location: "local-disk".to_owned(),
        });
        prop_assert!(!obs.admits_content());

        // Ledger records once, treats identical re-record as idempotent, and rejects conflicts.
        let mut ledger = ReceiptLedger::new();
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.record(verified.clone()), Ok(()));
        prop_assert_eq!(ledger.record(verified.clone()), Ok(()));
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.get(&receipt_id), Some(&verified));
        prop_assert_eq!(ledger.count_by_assertion(Assertion::VerifiedPresent), 1);
        prop_assert_eq!(ledger.active_count_at(valid_from), 1);

        let conflicting_ctx = ReceiptContext {
            epoch: epoch.wrapping_add(1),
            ..ctx
        };
        let conflicting = issuer
            .verify_present(&content, challenge, &scope, conflicting_ctx)
            .unwrap();
        let conflicting_verified = verify(&registry, &conflicting, valid_from).unwrap();
        prop_assert_eq!(
            ledger.record(conflicting_verified),
            Err(ReceiptError::DuplicateId(receipt_id))
        );

        let after_expiry = ledger.summary_at(valid_until + 1);
        prop_assert_eq!(after_expiry.total, 1);
        prop_assert_eq!(after_expiry.verified_present, 1);
        prop_assert_eq!(after_expiry.active_at_now, 0);
        prop_assert_eq!(after_expiry.expired_at_now, 1);
    }
}
