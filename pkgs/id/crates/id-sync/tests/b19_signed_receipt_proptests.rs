//! Property-based tests for `id_sync::federation::slices::b19_signed_receipt` (#10250, #4406).

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::{BindingError, BindingRegistry};
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Holding, InventoryObservation, Issuer, RECEIPT_DOMAIN, ReceiptContext, ReceiptError,
    ReceiptLedger, SignedReceipt, check_presence, presence_response, verify,
};
use proptest::prelude::*;

fn ctx_with(
    receipt_id: [u8; 32],
    recipient_key: [u8; 32],
    issued_at: u64,
    epoch: u64,
    valid_from: u64,
    valid_until: u64,
) -> ReceiptContext {
    ReceiptContext {
        receipt_id,
        recipient_key,
        issued_at,
        epoch,
        valid_from,
        valid_until,
    }
}

fn bound_registry(identity: &str, issuer: &Issuer) -> Result<BindingRegistry, TestCaseError> {
    let mut registry = BindingRegistry::new();
    if registry.bind(identity, issuer.verifying_key()).is_err() {
        return Err(TestCaseError::fail("failed to bind issuer verifying key"));
    }
    Ok(registry)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn signed_receipt_encode_decode_roundtrip_and_trailing_byte_rejection(
        seed in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        issued_at in 0u64..1_000_000u64,
        retention_delta in 1u64..10_000u64,
        epoch in any::<u64>(),
        valid_from in 0u64..1_000_000u64,
        valid_span in 0u64..100_000u64,
        trailing in prop::collection::vec(any::<u8>(), 1..32),
        scope in "[a-z0-9._/-]{1,24}",
    ) {
        let issuer = Issuer::new(
            "node-alpha",
            SigningKey::from_bytes(&seed),
            policy_digest,
            retention_delta.saturating_add(100),
        );
        let until = issued_at.saturating_add(retention_delta);
        let valid_until = valid_from.saturating_add(valid_span);
        let ctx = ctx_with(receipt_id, recipient_key, issued_at, epoch, valid_from, valid_until);
        let Ok(receipt) = issuer.retain_until(payload_digest, &scope, until, ctx) else {
            return Err(TestCaseError::fail("retain_until should succeed within policy cap"));
        };

        let encoded = receipt.encode();
        let Ok(decoded) = SignedReceipt::decode(&encoded) else {
            return Err(TestCaseError::fail("decode should round-trip valid encoded receipt"));
        };
        prop_assert_eq!(&decoded, &receipt);

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(SignedReceipt::decode(&with_trailing), Err(ReceiptError::Malformed));

        let truncated = &encoded[..encoded.len().saturating_sub(1)];
        prop_assert_eq!(SignedReceipt::decode(truncated), Err(ReceiptError::Malformed));
    }

    #[test]
    fn unknown_assertion_tag_is_rejected(
        seed in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        bad_tag in any::<u8>().prop_filter("outside known assertion tags 1..=3", |t| !matches!(t, 1 | 2 | 3)),
    ) {
        let issuer = Issuer::new("node-tag", SigningKey::from_bytes(&seed), policy_digest, 500);
        let ctx = ctx_with(receipt_id, recipient_key, 100, 1, 100, 200);
        let Ok(receipt) = issuer.retain_until(payload_digest, "scope.main", 200, ctx) else {
            return Err(TestCaseError::fail("retain_until failed unexpectedly"));
        };
        let mut wire = receipt.encode();
        let tag_offset = RECEIPT_DOMAIN.len().saturating_add(32);
        let Some(slot) = wire.get_mut(tag_offset) else {
            return Err(TestCaseError::fail("encoded receipt shorter than header"));
        };
        *slot = bad_tag;
        prop_assert_eq!(SignedReceipt::decode(&wire), Err(ReceiptError::UnknownAssertion(bad_tag)));
    }

    #[test]
    fn retain_until_policy_cap_and_validity_window_bounds(
        seed in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        issued_at in 10u64..1_000_000u64,
        max_retention in 10u64..50_000u64,
        extra in 1u64..5_000u64,
        valid_from in 10u64..1_000_000u64,
        valid_span in 1u64..50_000u64,
    ) {
        let issuer = Issuer::new("node-cap", SigningKey::from_bytes(&seed), policy_digest, max_retention);
        let valid_until = valid_from.saturating_add(valid_span);
        let ctx = ctx_with(receipt_id, recipient_key, issued_at, 7, valid_from, valid_until);

        // Non-positive retention window is refused.
        prop_assert_eq!(
            issuer.retain_until(payload_digest, "scope.a", issued_at, ctx),
            Err(ReceiptError::InvalidInterval)
        );

        // Exceeding policy cap is refused with the exact cap.
        let cap = issued_at.saturating_add(max_retention);
        let over_cap = cap.saturating_add(extra);
        if over_cap > cap {
            prop_assert_eq!(
                issuer.retain_until(payload_digest, "scope.a", over_cap, ctx),
                Err(ReceiptError::UnboundedRetention { cap })
            );
        }

        // Inverted validity interval is refused.
        let bad_ctx = ctx_with(receipt_id, recipient_key, issued_at, 7, valid_until.saturating_add(1), valid_from);
        prop_assert_eq!(
            issuer.retain_until(payload_digest, "scope.a", cap, bad_ctx),
            Err(ReceiptError::InvalidInterval)
        );

        // Valid receipt verifies inside [valid_from, valid_until] and fails outside it.
        let Ok(receipt) = issuer.retain_until(payload_digest, "scope.a", cap, ctx) else {
            return Err(TestCaseError::fail("retain_until at exact cap should succeed"));
        };
        let registry = bound_registry("node-cap", &issuer)?;
        prop_assert_eq!(verify(&registry, &receipt, valid_from.saturating_sub(1)), Err(ReceiptError::NotYetValid));
        let Ok(verified_start) = verify(&registry, &receipt, valid_from) else {
            return Err(TestCaseError::fail("verify should succeed at valid_from"));
        };
        prop_assert_eq!(verified_start.assertion(), Assertion::RetainedUntil);
        prop_assert!(verify(&registry, &receipt, valid_until).is_ok());
        prop_assert_eq!(verify(&registry, &receipt, valid_until.saturating_add(1)), Err(ReceiptError::Expired));
    }

    #[test]
    fn verify_present_and_check_presence_binding(
        seed in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..128),
        flip_idx in any::<usize>(),
    ) {
        let issuer = Issuer::new("node-present", SigningKey::from_bytes(&seed), policy_digest, 1_000);
        let ctx = ctx_with(receipt_id, recipient_key, 50, 2, 50, 150);
        let Ok(receipt) = issuer.verify_present(&content, challenge, "scope.present", ctx) else {
            return Err(TestCaseError::fail("verify_present should succeed"));
        };
        prop_assert_eq!(receipt.body.claim.assertion(), Assertion::VerifiedPresent);
        prop_assert_eq!(check_presence(&receipt.body, &content), Ok(()));
        prop_assert_eq!(presence_response(&challenge, &content), presence_response(&challenge, &content));

        let mut tampered = content.clone();
        let idx = flip_idx % tampered.len();
        if let Some(byte) = tampered.get_mut(idx) {
            *byte ^= 0x01;
        }
        prop_assert_eq!(check_presence(&receipt.body, &tampered), Err(ReceiptError::PresenceMismatch));

        let Ok(retained) = issuer.retain_until(receipt.body.payload_digest, "scope.present", 200, ctx) else {
            return Err(TestCaseError::fail("retain_until should succeed"));
        };
        prop_assert_eq!(check_presence(&retained.body, &content), Err(ReceiptError::PresenceMismatch));
    }

    #[test]
    fn verify_checks_binding_before_signature_and_detects_tampering(
        seed in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        sig_flip_idx in 0usize..64usize,
    ) {
        let issuer = Issuer::new("node-signer", SigningKey::from_bytes(&seed), policy_digest, 1_000);
        let ctx = ctx_with(receipt_id, recipient_key, 100, 3, 100, 300);
        let Ok(mut receipt) = issuer.retain_until(payload_digest, "scope.bind", 200, ctx) else {
            return Err(TestCaseError::fail("retain_until should succeed"));
        };

        // Unbound key fails with BindingError before signature verification.
        let empty_registry = BindingRegistry::new();
        let binding_refused = matches!(
            verify(&empty_registry, &receipt, 150),
            Err(ReceiptError::Binding(BindingError::UnknownIdentity(_) | BindingError::UnboundKey { .. }))
        );
        prop_assert!(binding_refused, "expected a binding refusal");

        // Key bound to a different identity fails with IdentityMismatch.
        let mut wrong_registry = BindingRegistry::new();
        if wrong_registry.bind("node-other", issuer.verifying_key()).is_err() {
            return Err(TestCaseError::fail("failed to bind key to node-other"));
        }
        prop_assert!(matches!(
            verify(&wrong_registry, &receipt, 150),
            Err(ReceiptError::Binding(BindingError::IdentityMismatch { .. }))
        ), "expected an identity-mismatch binding refusal");

        // Bound key with corrupted signature fails with BadSignature.
        let registry = bound_registry("node-signer", &issuer)?;
        if let Some(byte) = receipt.signature.get_mut(sig_flip_idx) {
            *byte ^= 0x80;
        }
        prop_assert_eq!(verify(&registry, &receipt, 150), Err(ReceiptError::BadSignature));
    }

    #[test]
    fn receipt_ledger_idempotency_conflict_and_summary_invariants(
        seed in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        id_a in any::<[u8; 32]>(),
        id_b in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        payload_a in any::<[u8; 32]>(),
        payload_b in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..64),
        query_now in 0u64..1_000u64,
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(payload_a != payload_b);

        let issuer = Issuer::new("node-ledger", SigningKey::from_bytes(&seed), policy_digest, 2_000);
        let registry = bound_registry("node-ledger", &issuer)?;

        let ctx_a = ctx_with(id_a, recipient_key, 100, 1, 100, 400);
        let ctx_b = ctx_with(id_b, recipient_key, 100, 1, 200, 600);
        let Ok(r_a) = issuer.retain_until(payload_a, "scope.ledger", 500, ctx_a) else {
            return Err(TestCaseError::fail("retain_until A failed"));
        };
        let Ok(r_a_conflict) = issuer.retain_until(payload_b, "scope.ledger", 500, ctx_a) else {
            return Err(TestCaseError::fail("retain_until A conflict failed"));
        };
        let Ok(r_b) = issuer.verify_present(&content, challenge, "scope.ledger", ctx_b) else {
            return Err(TestCaseError::fail("verify_present B failed"));
        };

        let Ok(v_a) = verify(&registry, &r_a, 200) else {
            return Err(TestCaseError::fail("verify A failed"));
        };
        let Ok(v_a_conflict) = verify(&registry, &r_a_conflict, 200) else {
            return Err(TestCaseError::fail("verify A conflict failed"));
        };
        let Ok(v_b) = verify(&registry, &r_b, 250) else {
            return Err(TestCaseError::fail("verify B failed"));
        };

        let mut ledger = ReceiptLedger::new();
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.record(v_a.clone()), Ok(()));
        // Idempotent duplicate record is a no-op.
        prop_assert_eq!(ledger.record(v_a.clone()), Ok(()));
        prop_assert_eq!(ledger.len(), 1);
        // Distinct receipt with same ReceiptId is refused.
        prop_assert_eq!(ledger.record(v_a_conflict), Err(ReceiptError::DuplicateId(id_a)));
        prop_assert_eq!(ledger.record(v_b), Ok(()));
        prop_assert_eq!(ledger.len(), 2);
        prop_assert_eq!(ledger.get(&id_a), Some(&v_a));

        let summary = ledger.summary_at(query_now);
        prop_assert_eq!(summary.total, ledger.len());
        prop_assert_eq!(
            summary.accepted.saturating_add(summary.retained_until).saturating_add(summary.verified_present),
            summary.total
        );
        prop_assert_eq!(summary.retained_until, ledger.count_by_assertion(Assertion::RetainedUntil));
        prop_assert_eq!(summary.verified_present, ledger.count_by_assertion(Assertion::VerifiedPresent));
        prop_assert_eq!(summary.active_at_now, ledger.active_count_at(query_now));

        let observation = Holding::StoredUnverified(InventoryObservation {
            payload_digest: payload_a,
            observed_at: 100,
            location: String::from("/local/cache"),
        });
        prop_assert!(!observation.admits_content());
    }
}
