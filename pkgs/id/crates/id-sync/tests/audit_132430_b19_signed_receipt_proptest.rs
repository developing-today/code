#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit suite for `id_sync::federation::slices::b19_signed_receipt` (#10250).

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Issuer, ReceiptContext, ReceiptError, ReceiptLedger, SignedReceipt, check_presence,
    presence_response, verify,
};
use proptest::prelude::*;

fn scope_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9/._-]{1,20}"
}

fn make_ctx(
    receipt_id: [u8; 32],
    recipient_key: [u8; 32],
    issued_at: u64,
    valid_from: u64,
    valid_until: u64,
) -> ReceiptContext {
    ReceiptContext {
        receipt_id,
        recipient_key,
        issued_at,
        epoch: 1,
        valid_from,
        valid_until,
    }
}

proptest! {
    #[test]
    fn signed_receipt_encode_decode_roundtrip_and_truncation_rejected(
        seed in any::<[u8; 32]>(),
        policy in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        scope in scope_strategy(),
        issued_at in 0u64..10_000,
        delta in 1u64..500,
    ) {
        let issuer = Issuer::new("node-a", SigningKey::from_bytes(&seed), policy, 1_000);
        let ctx = make_ctx(receipt_id, recipient_key, issued_at, issued_at, issued_at + delta);
        let receipt = issuer
            .retain_until(payload_digest, &scope, issued_at + delta, ctx)
            .unwrap();

        let encoded = receipt.encode();
        let decoded = SignedReceipt::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, receipt);

        if !encoded.is_empty() {
            let truncated = &encoded[..encoded.len() - 1];
            prop_assert_eq!(SignedReceipt::decode(truncated), Err(ReceiptError::Malformed));
        }
    }

    #[test]
    fn verify_enforces_validity_window_binding_and_signature(
        seed in any::<[u8; 32]>(),
        policy in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        content in proptest::collection::vec(any::<u8>(), 0..64),
        challenge in any::<[u8; 32]>(),
        scope in scope_strategy(),
        valid_from in 1u64..10_000,
        span in 0u64..1_000,
        flip_idx in 0usize..64,
    ) {
        let valid_until = valid_from + span;
        let issuer = Issuer::new("issuer-1", SigningKey::from_bytes(&seed), policy, 2_000);
        let ctx = make_ctx(receipt_id, recipient_key, valid_from, valid_from, valid_until);
        let receipt = issuer.verify_present(&content, challenge, &scope, ctx).unwrap();

        let empty_reg = BindingRegistry::new();
        prop_assert!(matches!(
            verify(&empty_reg, &receipt, valid_from),
            Err(ReceiptError::Binding(_))
        ));

        let mut reg = BindingRegistry::new();
        reg.bind("issuer-1", issuer.verifying_key()).unwrap();

        let ok_start = verify(&reg, &receipt, valid_from).unwrap();
        prop_assert_eq!(ok_start.assertion(), Assertion::VerifiedPresent);
        let ok_end = verify(&reg, &receipt, valid_until).unwrap();
        prop_assert_eq!(&ok_end.receipt, &receipt);

        prop_assert_eq!(
            verify(&reg, &receipt, valid_from - 1),
            Err(ReceiptError::NotYetValid)
        );
        prop_assert_eq!(
            verify(&reg, &receipt, valid_until + 1),
            Err(ReceiptError::Expired)
        );

        let mut tampered = receipt;
        tampered.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(
            verify(&reg, &tampered, valid_from),
            Err(ReceiptError::BadSignature)
        );
    }

    #[test]
    fn retain_until_rejects_invalid_intervals_and_unbounded_retention(
        seed in any::<[u8; 32]>(),
        policy in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        issued_at in 10u64..10_000,
        max_retention in 1u64..500,
        excess in 1u64..500,
    ) {
        let issuer = Issuer::new("issuer-cap", SigningKey::from_bytes(&seed), policy, max_retention);
        let ctx = make_ctx(receipt_id, recipient_key, issued_at, issued_at, issued_at + max_retention);

        prop_assert_eq!(
            issuer.retain_until(payload_digest, "scope/a", issued_at, ctx),
            Err(ReceiptError::InvalidInterval)
        );

        let cap = issued_at.saturating_add(max_retention);
        prop_assert_eq!(
            issuer.retain_until(payload_digest, "scope/a", cap + excess, ctx),
            Err(ReceiptError::UnboundedRetention { cap })
        );

        let inverted_ctx = make_ctx(receipt_id, recipient_key, issued_at, issued_at + 10, issued_at + 5);
        prop_assert_eq!(
            issuer.retain_until(payload_digest, "scope/a", issued_at + 1, inverted_ctx),
            Err(ReceiptError::InvalidInterval)
        );
    }

    #[test]
    fn presence_check_and_ledger_idempotency_and_duplicate_conflict(
        seed in any::<[u8; 32]>(),
        policy in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        content in proptest::collection::vec(any::<u8>(), 1..64),
        challenge in any::<[u8; 32]>(),
    ) {
        let issuer = Issuer::new("issuer-p", SigningKey::from_bytes(&seed), policy, 500);
        let ctx = make_ctx(receipt_id, recipient_key, 100, 100, 200);
        let r1 = issuer.verify_present(&content, challenge, "scope/p", ctx).unwrap();

        prop_assert_eq!(check_presence(&r1.body, &content), Ok(()));
        prop_assert_eq!(
            presence_response(&challenge, &content),
            presence_response(&challenge, &content)
        );

        let mut mutated = content.clone();
        mutated[0] ^= 0xff;
        prop_assert_eq!(
            check_presence(&r1.body, &mutated),
            Err(ReceiptError::PresenceMismatch)
        );

        let mut reg = BindingRegistry::new();
        reg.bind("issuer-p", issuer.verifying_key()).unwrap();
        let v1 = verify(&reg, &r1, 150).unwrap();

        let mut ledger = ReceiptLedger::new();
        prop_assert_eq!(ledger.record(v1.clone()), Ok(()));
        prop_assert_eq!(ledger.record(v1), Ok(()));
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.count_by_assertion(Assertion::VerifiedPresent), 1);

        let r2 = issuer.verify_present(&mutated, challenge, "scope/p", ctx).unwrap();
        let v2 = verify(&reg, &r2, 150).unwrap();
        prop_assert_eq!(ledger.record(v2), Err(ReceiptError::DuplicateId(receipt_id)));
    }
}
