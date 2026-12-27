//! Property-based tests for `federation::slices::b19_signed_receipt` (#10250).
//!
//! Covers wire encode/decode round-trips and unknown-tag/trailing-byte
//! rejection, `Issuer::retain_until` policy cap and interval checks,
//! `Issuer::verify_present` + `check_presence`, B05-bound `verify`
//! validity windows and tamper rejection, `Holding::admits_content`,
//! and `ReceiptLedger` deduplication and observability summaries.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Holding, InventoryObservation, Issuer, RECEIPT_DOMAIN, ReceiptContext, ReceiptError,
    ReceiptLedger, SignedReceipt, check_presence, verify,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_scope() -> impl Strategy<Value = String> {
    "[a-z0-9:_-]{1,20}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn retain_until_respects_bounds_and_wire_roundtrip(
        signer_seed in arb_bytes32(),
        receipt_id in arb_bytes32(),
        payload_digest in arb_bytes32(),
        recipient_key in arb_bytes32(),
        policy_digest in arb_bytes32(),
        scope in arb_scope(),
        issued_at in 100u64..=10_000,
        max_retention in 1u64..=5_000,
        requested_delta in 0u64..=6_000,
        valid_span in 0u64..=2_000,
    ) {
        let key = SigningKey::from_bytes(&signer_seed);
        let issuer = Issuer::new("node-issuer", key, policy_digest, max_retention);
        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at,
            epoch: 1,
            valid_from: issued_at,
            valid_until: issued_at.saturating_add(valid_span),
        };
        let until = issued_at.saturating_add(requested_delta);
        let cap = issued_at.saturating_add(max_retention);

        let res = issuer.retain_until(payload_digest, &scope, until, ctx);
        if requested_delta == 0 {
            prop_assert_eq!(res, Err(ReceiptError::InvalidInterval));
        } else if until > cap {
            prop_assert_eq!(res, Err(ReceiptError::UnboundedRetention { cap }));
        } else {
            let receipt = res.expect("valid retention commitment must succeed");
            prop_assert_eq!(receipt.body.claim.assertion(), Assertion::RetainedUntil);
            prop_assert_eq!(Assertion::RetainedUntil.as_str(), "retained_until");

            let encoded = receipt.encode();
            let decoded = SignedReceipt::decode(&encoded).expect("canonical bytes must decode");
            prop_assert_eq!(&decoded, &receipt);

            // Trailing byte must be rejected.
            let mut trailing = encoded.clone();
            trailing.push(0x00);
            prop_assert_eq!(SignedReceipt::decode(&trailing), Err(ReceiptError::Malformed));

            // Unknown assertion tag (e.g., 0 or 4) must be rejected.
            let mut bad_tag = encoded;
            let tag_offset = RECEIPT_DOMAIN.len() + 32;
            bad_tag[tag_offset] = 99;
            prop_assert_eq!(
                SignedReceipt::decode(&bad_tag),
                Err(ReceiptError::UnknownAssertion(99))
            );
        }
    }

    #[test]
    fn verify_present_checks_content_binding_and_bound_verification_windows(
        signer_seed in arb_bytes32(),
        receipt_id in arb_bytes32(),
        recipient_key in arb_bytes32(),
        policy_digest in arb_bytes32(),
        challenge in arb_bytes32(),
        content in prop::collection::vec(any::<u8>(), 1..=64),
        scope in arb_scope(),
        valid_from in 100u64..=1_000,
        valid_span in 1u64..=500,
    ) {
        let valid_until = valid_from + valid_span;
        let key = SigningKey::from_bytes(&signer_seed);
        let issuer = Issuer::new("node-a", key, policy_digest, 3_600);
        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at: valid_from,
            epoch: 2,
            valid_from,
            valid_until,
        };

        let receipt = issuer
            .verify_present(&content, challenge, &scope, ctx)
            .expect("verify_present must succeed");
        prop_assert_eq!(check_presence(&receipt.body, &content), Ok(()));

        let mut wrong_content = content;
        wrong_content[0] ^= 0xFF;
        prop_assert_eq!(
            check_presence(&receipt.body, &wrong_content),
            Err(ReceiptError::PresenceMismatch)
        );

        // Unbound registry fails with Binding error before signature check.
        let empty_reg = BindingRegistry::new();
        prop_assert!(matches!(
            verify(&empty_reg, &receipt, valid_from),
            Err(ReceiptError::Binding(_))
        ));

        // Bound registry enforces validity window and signature.
        let mut reg = BindingRegistry::new();
        reg.bind("node-a", issuer.verifying_key()).expect("bind succeeds");
        prop_assert_eq!(
            verify(&reg, &receipt, valid_from - 1),
            Err(ReceiptError::NotYetValid)
        );
        prop_assert_eq!(
            verify(&reg, &receipt, valid_until + 1),
            Err(ReceiptError::Expired)
        );

        let verified = verify(&reg, &receipt, valid_from).expect("valid within window");
        prop_assert_eq!(verified.assertion(), Assertion::VerifiedPresent);
        prop_assert!(!Holding::Receipt(Box::new(verified.clone())).admits_content());
        let unverified = Holding::StoredUnverified(InventoryObservation {
            payload_digest: receipt.body.payload_digest,
            observed_at: valid_from,
            location: "disk".to_owned(),
        });
        prop_assert!(!unverified.admits_content());

        let mut bad_sig = receipt;
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(
            verify(&reg, &bad_sig, valid_from),
            Err(ReceiptError::BadSignature)
        );

        // Ledger idempotency, conflict rejection, and summary counts.
        let mut ledger = ReceiptLedger::new();
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.record(verified.clone()), Ok(()));
        prop_assert_eq!(ledger.record(verified.clone()), Ok(()));
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.count_by_assertion(Assertion::VerifiedPresent), 1);
        prop_assert_eq!(ledger.active_count_at(valid_from), 1);

        let sum_active = ledger.summary_at(valid_from);
        prop_assert_eq!(sum_active.total, 1);
        prop_assert_eq!(sum_active.verified_present, 1);
        prop_assert_eq!(sum_active.active_at_now, 1);
        prop_assert_eq!(sum_active.expired_at_now, 0);

        let sum_expired = ledger.summary_at(valid_until + 1);
        prop_assert_eq!(sum_expired.active_at_now, 0);
        prop_assert_eq!(sum_expired.expired_at_now, 1);

        let mut conflicting = verified;
        conflicting.receipt.body.epoch = conflicting.receipt.body.epoch.wrapping_add(1);
        prop_assert_eq!(
            ledger.record(conflicting),
            Err(ReceiptError::DuplicateId(receipt_id))
        );
    }
}
