//! Property-based tests for `id_sync::federation::slices::b19_signed_receipt`:
//! canonical encode/decode round-trips, `Issuer::retain_until` and
//! `Issuer::verify_present`, `check_presence`, retention-cap and interval
//! enforcement, `verify` check ordering, `ReceiptLedger` duplicate rejection
//! and summary conservation, and `Holding::Inventory` non-admission.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Holding, InventoryObservation, Issuer, PRESENCE_DOMAIN, RECEIPT_DOMAIN,
    ReceiptContext, ReceiptError, ReceiptLedger, SignedReceipt, check_presence, presence_response,
    verify,
};
use proptest::prelude::*;

fn make_issuer_and_registry(
    seed: u8,
    identity: &str,
    max_retention: u64,
) -> Result<(Issuer, BindingRegistry), String> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let vk = key.verifying_key().to_bytes();
    let issuer = Issuer::new(identity, key, [seed.wrapping_add(3); 32], max_retention);
    let mut registry = BindingRegistry::new();
    registry
        .bind(identity, vk)
        .map_err(|err| format!("bind failed: {err:?}"))?;
    Ok((issuer, registry))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn retain_until_and_verify_present_roundtrip_and_check_presence(
        seed in 1_u8..=250_u8,
        receipt_id_r in any::<[u8; 32]>(),
        receipt_id_p in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..=96),
        scope in "[a-z][a-z0-9:/_-]{1,20}",
        issued_at in 100_u64..=100_000_u64,
        retain_delta in 1_u64..=5_000_u64,
        valid_span in 0_u64..=5_000_u64,
        epoch in 0_u64..=1_000_u64,
    ) {
        prop_assert_eq!(RECEIPT_DOMAIN, b"id-sync/b19-receipt/v1");
        prop_assert_eq!(PRESENCE_DOMAIN, b"id-sync/b19-presence/v1");
        prop_assert_eq!(Assertion::ALL.len(), 3);

        let (issuer, registry) = match make_issuer_and_registry(seed, "alice", 10_000) {
            Ok(pair) => pair,
            Err(err) => return Err(TestCaseError::fail(err)),
        };

        let ctx_r = ReceiptContext {
            receipt_id: receipt_id_r,
            recipient_key,
            issued_at,
            epoch,
            valid_from: issued_at,
            valid_until: issued_at.saturating_add(valid_span),
        };
        let until = issued_at.saturating_add(retain_delta);
        let retained = match issuer.retain_until([seed; 32], &scope, until, ctx_r) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("retain_until failed: {err:?}"))),
        };
        let encoded_r = retained.encode();
        let decoded_r = match SignedReceipt::decode(&encoded_r) {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("decode retained failed: {err:?}"))),
        };
        prop_assert_eq!(&decoded_r, &retained);
        prop_assert!(decoded_r.body.is_valid_at(issued_at));
        prop_assert_eq!(
            check_presence(&decoded_r.body, &content),
            Err(ReceiptError::PresenceMismatch)
        );
        let verified_r = match verify(&registry, &decoded_r, issued_at) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("verify retained failed: {err:?}"))),
        };
        prop_assert_eq!(verified_r.assertion(), Assertion::RetainedUntil);

        let ctx_p = ReceiptContext {
            receipt_id: receipt_id_p,
            recipient_key,
            issued_at,
            epoch,
            valid_from: issued_at,
            valid_until: issued_at.saturating_add(valid_span),
        };
        let present = match issuer.verify_present(&content, challenge, &scope, ctx_p) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("verify_present failed: {err:?}"))),
        };
        let encoded_p = present.encode();
        let decoded_p = match SignedReceipt::decode(&encoded_p) {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("decode present failed: {err:?}"))),
        };
        prop_assert_eq!(&decoded_p, &present);
        prop_assert_eq!(check_presence(&decoded_p.body, &content), Ok(()));
        prop_assert_eq!(
            presence_response(&challenge, &content),
            presence_response(&challenge, &content)
        );

        let mut mutated = content;
        if let Some(first) = mutated.first_mut() {
            *first ^= 0xFF;
        }
        prop_assert_eq!(
            check_presence(&decoded_p.body, &mutated),
            Err(ReceiptError::PresenceMismatch)
        );

        let verified_p = match verify(&registry, &decoded_p, issued_at) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("verify present failed: {err:?}"))),
        };
        prop_assert_eq!(verified_p.assertion(), Assertion::VerifiedPresent);
    }

    #[test]
    fn retention_cap_and_invalid_intervals_are_refused(
        seed in 1_u8..=250_u8,
        issued_at in 100_u64..=50_000_u64,
        max_retention in 10_u64..=5_000_u64,
        overshoot in 1_u64..=1_000_u64,
    ) {
        let (issuer, _registry) = match make_issuer_and_registry(seed, "alice", max_retention) {
            Ok(pair) => pair,
            Err(err) => return Err(TestCaseError::fail(err)),
        };
        let valid_ctx = ReceiptContext {
            receipt_id: [1_u8; 32],
            recipient_key: [2_u8; 32],
            issued_at,
            epoch: 1,
            valid_from: issued_at,
            valid_until: issued_at.saturating_add(100),
        };

        // Retention ending at or before issued_at is InvalidInterval.
        prop_assert_eq!(
            issuer.retain_until([9_u8; 32], "scope", issued_at, valid_ctx),
            Err(ReceiptError::InvalidInterval)
        );

        // Retention exceeding issued_at + max_retention is UnboundedRetention.
        let cap = issued_at.saturating_add(max_retention);
        prop_assert_eq!(
            issuer.retain_until([9_u8; 32], "scope", cap.saturating_add(overshoot), valid_ctx),
            Err(ReceiptError::UnboundedRetention { cap })
        );

        // Inverted validity interval is InvalidInterval.
        let bad_ctx = ReceiptContext {
            valid_from: issued_at.saturating_add(10),
            valid_until: issued_at.saturating_add(9),
            ..valid_ctx
        };
        prop_assert_eq!(
            issuer.verify_present(b"payload", [3_u8; 32], "scope", bad_ctx),
            Err(ReceiptError::InvalidInterval)
        );
    }

    #[test]
    fn verify_enforces_binding_signature_and_time_window(
        seed in 1_u8..=250_u8,
        valid_from in 10_u64..=50_000_u64,
        span in 0_u64..=5_000_u64,
        sig_idx in 0_usize..64_usize,
        sig_mask in 1_u8..=255_u8,
    ) {
        let valid_until = valid_from.saturating_add(span);
        let (issuer, registry) = match make_issuer_and_registry(seed, "alice", 10_000) {
            Ok(pair) => pair,
            Err(err) => return Err(TestCaseError::fail(err)),
        };
        let ctx = ReceiptContext {
            receipt_id: [seed; 32],
            recipient_key: [4_u8; 32],
            issued_at: valid_from,
            epoch: 1,
            valid_from,
            valid_until,
        };
        let receipt = match issuer.verify_present(b"hello", [5_u8; 32], "scope", ctx) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("verify_present failed: {err:?}"))),
        };

        // Empty binding registry must fail with Binding error before signature/time checks.
        let empty_registry = BindingRegistry::new();
        prop_assert!(matches!(
            verify(&empty_registry, &receipt, valid_from),
            Err(ReceiptError::Binding(_))
        ));

        // Flipping any signature bit must fail with BadSignature.
        let mut tampered = receipt.clone();
        if let Some(byte) = tampered.signature.get_mut(sig_idx) {
            *byte ^= sig_mask;
        }
        prop_assert_eq!(
            verify(&registry, &tampered, valid_from),
            Err(ReceiptError::BadSignature)
        );

        // Before valid_from -> NotYetValid; after valid_until -> Expired.
        prop_assert_eq!(
            verify(&registry, &receipt, valid_from.saturating_sub(1)),
            Err(ReceiptError::NotYetValid)
        );
        prop_assert_eq!(
            verify(&registry, &receipt, valid_until.saturating_add(1)),
            Err(ReceiptError::Expired)
        );
    }

    #[test]
    fn receipt_ledger_rejects_duplicates_and_conserves_summary_counts(
        seed in 1_u8..=250_u8,
        ids in prop::collection::btree_set(1_u8..=200_u8, 1..=8),
        query_now in 50_u64..=300_u64,
    ) {
        let (issuer, registry) = match make_issuer_and_registry(seed, "alice", 10_000) {
            Ok(pair) => pair,
            Err(err) => return Err(TestCaseError::fail(err)),
        };
        let mut ledger = ReceiptLedger::new();
        prop_assert!(ledger.is_empty());

        for (idx, id_byte) in ids.iter().copied().enumerate() {
            let rid = [id_byte; 32];
            let valid_from = 100_u64;
            let valid_until = 100_u64.saturating_add(u64::from(id_byte));
            let ctx = ReceiptContext {
                receipt_id: rid,
                recipient_key: [7_u8; 32],
                issued_at: 100,
                epoch: 1,
                valid_from,
                valid_until,
            };
            let signed = if idx % 2 == 0 {
                issuer.retain_until([id_byte; 32], "s", 200, ctx)
            } else {
                issuer.verify_present(&[id_byte; 4], [id_byte; 32], "s", ctx)
            };
            let signed = match signed {
                Ok(r) => r,
                Err(err) => return Err(TestCaseError::fail(format!("issue failed: {err:?}"))),
            };
            let verified = match verify(&registry, &signed, valid_from) {
                Ok(v) => v,
                Err(err) => return Err(TestCaseError::fail(format!("verify failed: {err:?}"))),
            };

            prop_assert_eq!(ledger.record(verified.clone()), Ok(()));
            // Re-recording the identical receipt is a no-op (production
            // contract, ReceiptLedger::record doc); a *different* receipt
            // under the same id is refused with DuplicateId.
            prop_assert_eq!(ledger.record(verified), Ok(()));
            let alt_ctx = ReceiptContext {
                receipt_id: rid,
                recipient_key: [7_u8; 32],
                issued_at: 100,
                epoch: 1,
                valid_from,
                valid_until,
            };
            let alt_signed = if idx % 2 == 0 {
                issuer.verify_present(&[id_byte; 4], [id_byte; 32], "s", alt_ctx)
            } else {
                issuer.retain_until([id_byte; 32], "s", 200, alt_ctx)
            };
            let alt_signed = match alt_signed {
                Ok(r) => r,
                Err(err) => return Err(TestCaseError::fail(format!("alt issue failed: {err:?}"))),
            };
            let alt_verified = match verify(&registry, &alt_signed, valid_from) {
                Ok(v) => v,
                Err(err) => return Err(TestCaseError::fail(format!("alt verify failed: {err:?}"))),
            };
            prop_assert_eq!(ledger.record(alt_verified), Err(ReceiptError::DuplicateId(rid)));
            prop_assert!(ledger.get(&rid).is_some());
        }

        let summary = ledger.summary_at(query_now);
        prop_assert_eq!(summary.total, ids.len());
        prop_assert_eq!(ledger.len(), ids.len());
        prop_assert_eq!(
            summary.accepted + summary.retained_until + summary.verified_present,
            summary.total
        );
        // summary_at counts a receipt as active only inside its validity
        // window and as expired only after valid_until (b19
        // ReceiptLedger::summary_at); a receipt queried before its
        // valid_from is neither. Every receipt here shares
        // valid_from = 100, so the not-yet-valid bucket is all-or-none
        // (minimal failing case: query_now = 50 < 100).
        let not_yet_valid = if query_now < 100 { ids.len() } else { 0 };
        prop_assert_eq!(
            summary.active_at_now + summary.expired_at_now + not_yet_valid,
            summary.total
        );
        prop_assert_eq!(summary.active_at_now, ledger.active_count_at(query_now));
        prop_assert_eq!(
            summary.retained_until,
            ledger.count_by_assertion(Assertion::RetainedUntil)
        );
        prop_assert_eq!(
            summary.verified_present,
            ledger.count_by_assertion(Assertion::VerifiedPresent)
        );
    }

    #[test]
    fn holding_inventory_never_admits_and_decode_never_panics(
        digest in any::<[u8; 32]>(),
        observed_at in any::<u64>(),
        raw in prop::collection::vec(any::<u8>(), 0..=192),
    ) {
        let obs = InventoryObservation {
            payload_digest: digest,
            observed_at,
            location: "local-disk".to_owned(),
        };
        let holding = Holding::StoredUnverified(obs);
        prop_assert!(!holding.admits_content());
        let _ = SignedReceipt::decode(&raw);
    }
}
