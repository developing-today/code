//! Property-based tests for `id_sync::federation::slices::b19_signed_receipt`
//! (Refs #10250, Refs #9110).
//!
//! Verifies wire encode/decode round-tripping and B05-bound verification of
//! `verified_present` and `retained_until` receipts, presence challenge
//! checking and tamper rejection, bounded retention enforcement, `ReceiptLedger`
//! summary accounting and duplicate rejection, and non-admission of
//! `Holding::StoredUnverified`.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Holding, InventoryObservation, Issuer, PRESENCE_DOMAIN, RECEIPT_DOMAIN,
    ReceiptContext, ReceiptError, ReceiptLedger, SignedReceipt, VerifiedReceipt, check_presence,
    verify,
};
use proptest::prelude::*;

fn ascii_name() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::char::range('a', 'z'), 3..14)
        .prop_map(|chars| format!("node-{}", chars.into_iter().collect::<String>()))
}

/// Issue a bounded `retained_until` receipt and verify it at issue time.
fn verified_retained(
    issuer: &Issuer,
    registry: &BindingRegistry,
    payload_digest: [u8; 32],
    scope: &str,
    until: u64,
    ctx: ReceiptContext,
) -> Result<VerifiedReceipt, TestCaseError> {
    let signed = issuer
        .retain_until(payload_digest, scope, until, ctx)
        .map_err(|err| TestCaseError::fail(format!("retain_until failed: {err:?}")))?;
    verify(registry, &signed, ctx.issued_at)
        .map_err(|err| TestCaseError::fail(format!("verify retain_until failed: {err:?}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn verified_present_receipt_round_trips_verifies_window_and_checks_presence(
        issuer_seed in 1u8..250,
        receipt_id in proptest::array::uniform32(any::<u8>()),
        recipient_key in proptest::array::uniform32(any::<u8>()),
        policy_digest in proptest::array::uniform32(any::<u8>()),
        challenge in proptest::array::uniform32(any::<u8>()),
        issuer_name in ascii_name(),
        scope in ascii_name(),
        content in proptest::collection::vec(any::<u8>(), 1..64),
        valid_from in 100u64..10_000,
        window_len in 10u64..1_000,
    ) {
        prop_assert_eq!(RECEIPT_DOMAIN, b"id-sync/b19-receipt/v1");
        prop_assert_eq!(PRESENCE_DOMAIN, b"id-sync/b19-presence/v1");

        let valid_until = valid_from + window_len;
        let issuer = Issuer::new(
            &issuer_name,
            SigningKey::from_bytes(&[issuer_seed; 32]),
            policy_digest,
            5_000,
        );
        let mut registry = BindingRegistry::new();
        registry
            .bind(&issuer_name, issuer.verifying_key())
            .map_err(|err| TestCaseError::fail(format!("bind failed: {err}")))?;

        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at: valid_from,
            epoch: 1,
            valid_from,
            valid_until,
        };
        let signed = issuer
            .verify_present(&content, challenge, &scope, ctx)
            .map_err(|err| TestCaseError::fail(format!("verify_present failed: {err:?}")))?;

        // Wire round-trip preserves exact receipt.
        let decoded = SignedReceipt::decode(&signed.encode())
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err:?}")))?;
        prop_assert_eq!(&decoded, &signed);

        // Validity interval enforcement.
        prop_assert_eq!(
            verify(&registry, &decoded, valid_from - 1),
            Err(ReceiptError::NotYetValid)
        );
        prop_assert!(verify(&registry, &decoded, valid_until + 1).is_err());

        let verified = verify(&registry, &decoded, valid_from)
            .map_err(|err| TestCaseError::fail(format!("verify at valid_from failed: {err:?}")))?;
        prop_assert_eq!(verified.assertion(), Assertion::VerifiedPresent);

        // Presence check passes for exact content and fails if mutated.
        prop_assert!(check_presence(&decoded.body, &content).is_ok());
        let mut tampered = content;
        tampered[0] ^= 0xff;
        prop_assert!(check_presence(&decoded.body, &tampered).is_err());
    }

    #[test]
    fn retain_until_enforces_bounded_retention_and_ledger_accounting(
        issuer_seed in 1u8..250,
        receipt_id_1 in proptest::array::uniform32(any::<u8>()),
        receipt_id_2 in proptest::array::uniform32(any::<u8>()),
        payload_digest in proptest::array::uniform32(any::<u8>()),
        recipient_key in proptest::array::uniform32(any::<u8>()),
        policy_digest in proptest::array::uniform32(any::<u8>()),
        issuer_name in ascii_name(),
        issued_at in 100u64..10_000,
        max_ret in 10u64..500,
    ) {
        prop_assume!(receipt_id_1 != receipt_id_2);

        let issuer = Issuer::new(
            &issuer_name,
            SigningKey::from_bytes(&[issuer_seed; 32]),
            policy_digest,
            max_ret,
        );
        let mut registry = BindingRegistry::new();
        registry
            .bind(&issuer_name, issuer.verifying_key())
            .map_err(|err| TestCaseError::fail(format!("bind failed: {err}")))?;

        let ctx1 = ReceiptContext {
            receipt_id: receipt_id_1,
            recipient_key,
            issued_at,
            epoch: 1,
            valid_from: issued_at,
            valid_until: issued_at + max_ret,
        };

        // 1. Non-increasing retention interval is refused.
        prop_assert_eq!(
            issuer.retain_until(payload_digest, "scope-a", issued_at, ctx1),
            Err(ReceiptError::InvalidInterval)
        );

        // 2. Exceeding max_retention is refused with UnboundedRetention.
        let expected_cap = issued_at.saturating_add(max_ret);
        prop_assert_eq!(
            issuer.retain_until(payload_digest, "scope-a", expected_cap + 1, ctx1),
            Err(ReceiptError::UnboundedRetention { cap: expected_cap })
        );

        // 3. Bounded retention succeeds, verifies, and records in ReceiptLedger.
        let ret_verified =
            verified_retained(&issuer, &registry, payload_digest, "scope-a", expected_cap, ctx1)?;

        let mut ledger = ReceiptLedger::new();
        prop_assert!(ledger.is_empty());
        ledger
            .record(ret_verified.clone())
            .map_err(|err| TestCaseError::fail(format!("ledger record failed: {err:?}")))?;
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.count_by_assertion(Assertion::RetainedUntil), 1);

        // Re-recording the identical receipt is an idempotent no-op
        // (b19_signed_receipt.rs:618-623); a *different* receipt under
        // the held id is refused as DuplicateId (:624).
        prop_assert_eq!(ledger.record(ret_verified), Ok(()));
        prop_assert_eq!(ledger.len(), 1);
        let mut other_digest = payload_digest;
        other_digest[0] ^= 0xff;
        let conflicting =
            verified_retained(&issuer, &registry, other_digest, "scope-b", expected_cap, ctx1)?;
        prop_assert_eq!(
            ledger.record(conflicting),
            Err(ReceiptError::DuplicateId(receipt_id_1))
        );
        prop_assert_eq!(ledger.len(), 1);

        // Summary accurately reflects active vs expired at boundary.
        let active_summary = ledger.summary_at(issued_at);
        prop_assert_eq!(active_summary.total, 1);
        prop_assert_eq!(active_summary.retained_until, 1);
        prop_assert_eq!(active_summary.active_at_now, 1);
        prop_assert_eq!(active_summary.expired_at_now, 0);

        let expired_summary = ledger.summary_at(expected_cap + 1);
        prop_assert_eq!(expired_summary.active_at_now, 0);
        prop_assert_eq!(expired_summary.expired_at_now, 1);

        // A distinct receipt id records alongside the first.
        let ctx2 = ReceiptContext {
            receipt_id: receipt_id_2,
            ..ctx1
        };
        let second =
            verified_retained(&issuer, &registry, payload_digest, "scope-a", expected_cap, ctx2)?;
        prop_assert_eq!(ledger.record(second), Ok(()));
        prop_assert_eq!(ledger.len(), 2);
        prop_assert_eq!(ledger.count_by_assertion(Assertion::RetainedUntil), 2);

        // StoredUnverified inventory observations never admit content.
        let obs = InventoryObservation {
            payload_digest,
            observed_at: issued_at,
            location: "disk://local".to_owned(),
        };
        prop_assert!(!Holding::StoredUnverified(obs).admits_content());
    }
}
