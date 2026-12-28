//! Property-based tests for `federation::slices::b19_signed_receipt` (B19, #10250).
//!
//! Covers canonical wire encoding/decoding round-trips and malformed-frame
//! rejection, issuer retention caps and presence-challenge verification, and
//! receipt-ledger idempotency, duplicate-id conflict, and summary accounting.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Holding, InventoryObservation, Issuer, RECEIPT_DOMAIN, ReceiptBody, ReceiptClaim,
    ReceiptContext, ReceiptError, ReceiptLedger, SignedReceipt, check_presence, verify,
};
use proptest::prelude::*;

fn claim_strategy() -> impl Strategy<Value = ReceiptClaim> {
    prop_oneof![
        Just(ReceiptClaim::Accepted),
        any::<u64>().prop_map(|until| ReceiptClaim::RetainedUntil { until }),
        (any::<[u8; 32]>(), any::<[u8; 32]>()).prop_map(|(challenge, response)| {
            ReceiptClaim::VerifiedPresent {
                challenge,
                response,
            }
        }),
    ]
}

proptest! {
    #[test]
    fn signed_receipt_wire_roundtrip_and_malformed_rejection(
        receipt_id in any::<[u8; 32]>(),
        claim in claim_strategy(),
        payload_digest in any::<[u8; 32]>(),
        signer in "[a-z0-9_-]{0,24}",
        signer_key in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        scope in "[a-z0-9:/_-]{0,24}",
        issued_at in any::<u64>(),
        epoch in any::<u64>(),
        policy_digest in any::<[u8; 32]>(),
        valid_from in any::<u64>(),
        valid_until in any::<u64>(),
        sig_lo in any::<[u8; 32]>(),
        sig_hi in any::<[u8; 32]>(),
        extra_byte in any::<u8>(),
        bad_tag in prop_oneof![Just(0u8), 4u8..=255u8],
        now in any::<u64>(),
    ) {
        let mut signature = [0u8; 64];
        signature[..32].copy_from_slice(&sig_lo);
        signature[32..].copy_from_slice(&sig_hi);

        let body = ReceiptBody {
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
        };
        prop_assert_eq!(
            body.is_valid_at(now),
            now >= valid_from && now <= valid_until
        );

        let receipt = SignedReceipt { body, signature };
        let encoded = receipt.encode();
        prop_assert_eq!(SignedReceipt::decode(&encoded), Ok(receipt));

        // Trailing bytes must be rejected.
        let mut with_trailing = encoded.clone();
        with_trailing.push(extra_byte);
        prop_assert_eq!(SignedReceipt::decode(&with_trailing), Err(ReceiptError::Malformed));

        // Truncated wire bytes must be rejected.
        let truncated = &encoded[..encoded.len() - 1];
        prop_assert_eq!(SignedReceipt::decode(truncated), Err(ReceiptError::Malformed));

        // Corrupted domain prefix must be rejected.
        let mut bad_domain = encoded.clone();
        bad_domain[0] ^= 0xff;
        prop_assert_eq!(SignedReceipt::decode(&bad_domain), Err(ReceiptError::Malformed));

        // Unknown assertion tag (including anything outside 1..=3) must fail with UnknownAssertion.
        let tag_idx = RECEIPT_DOMAIN.len() + 32;
        let mut bad_tag_bytes = encoded;
        bad_tag_bytes[tag_idx] = bad_tag;
        prop_assert_eq!(
            SignedReceipt::decode(&bad_tag_bytes),
            Err(ReceiptError::UnknownAssertion(bad_tag))
        );
    }

    #[test]
    fn issuer_retain_until_and_presence_verification_invariants(
        key_seed in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..=64),
        issued_at in 10u64..=10_000,
        max_retention in 1u64..=5_000,
        until_offset in 0u64..=6_000,
        valid_from in 10u64..=10_000,
        window_len in 0u64..=5_000,
        probe_time in 0u64..=20_000,
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let issuer = Issuer::new("node-alpha", signing_key, policy_digest, max_retention);
        let valid_until = valid_from.saturating_add(window_len);
        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at,
            epoch: 1,
            valid_from,
            valid_until,
        };

        // Check retain_until boundary enforcement.
        let until = issued_at.saturating_add(until_offset);
        let retain_res = issuer.retain_until([0x55; 32], "global", until, ctx);
        let cap = issued_at.saturating_add(max_retention);
        if until <= issued_at {
            prop_assert_eq!(retain_res, Err(ReceiptError::InvalidInterval));
        } else if until > cap {
            prop_assert_eq!(retain_res, Err(ReceiptError::UnboundedRetention { cap }));
        } else {
            prop_assert!(retain_res.is_ok());
        }

        // Check verify_present + check_presence + bound signature verification.
        let present = match issuer.verify_present(&content, challenge, "global", ctx) {
            Ok(r) => r,
            Err(e) => {
                prop_assert!(false, "verify_present failed: {:?}", e);
                return Ok(());
            }
        };
        prop_assert_eq!(check_presence(&present.body, &content), Ok(()));

        let mut altered_content = content;
        altered_content[0] ^= 0x01;
        prop_assert_eq!(
            check_presence(&present.body, &altered_content),
            Err(ReceiptError::PresenceMismatch)
        );

        // Unbound registry fails with a Binding error before crypto verification.
        let empty_registry = BindingRegistry::new();
        prop_assert!(matches!(
            verify(&empty_registry, &present, valid_from),
            Err(ReceiptError::Binding(_))
        ));

        let mut registry = BindingRegistry::new();
        if let Err(e) = registry.bind("node-alpha", issuer.verifying_key()) {
            prop_assert!(false, "registry bind failed: {:?}", e);
            return Ok(());
        }

        // Bound verification checks validity window accurately.
        let verified_res = verify(&registry, &present, probe_time);
        if probe_time < valid_from {
            prop_assert_eq!(verified_res, Err(ReceiptError::NotYetValid));
        } else if probe_time > valid_until {
            prop_assert_eq!(verified_res, Err(ReceiptError::Expired));
        } else {
            let verified = match verified_res {
                Ok(v) => v,
                Err(e) => {
                    prop_assert!(false, "expected verified receipt, got {:?}", e);
                    return Ok(());
                }
            };
            prop_assert_eq!(verified.assertion(), Assertion::VerifiedPresent);
            prop_assert!(!Holding::Receipt(Box::new(verified)).admits_content());
        }

        // Flipping a signature byte on a bound receipt fails with BadSignature.
        let mut bad_sig = present;
        bad_sig.signature[0] ^= 0x80;
        prop_assert_eq!(verify(&registry, &bad_sig, valid_from), Err(ReceiptError::BadSignature));
    }

    #[test]
    fn receipt_ledger_idempotency_conflict_and_summary_invariants(
        key_seed in any::<[u8; 32]>(),
        windows in prop::collection::vec((10u64..=500, 1u64..=200, any::<bool>()), 1..=6),
        now in 0u64..=800,
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let issuer = Issuer::new("node-beta", signing_key, [0xaa; 32], 10_000);
        let mut registry = BindingRegistry::new();
        if let Err(e) = registry.bind("node-beta", issuer.verifying_key()) {
            prop_assert!(false, "bind failed: {:?}", e);
            return Ok(());
        }

        let mut ledger = ReceiptLedger::new();
        let mut first_id = [0u8; 32];
        for (idx, (start, span, is_retain)) in windows.iter().copied().enumerate() {
            let mut id = [0u8; 32];
            id[0] = (idx as u8).saturating_add(1);
            if idx == 0 {
                first_id = id;
            }
            let ctx = ReceiptContext {
                receipt_id: id,
                recipient_key: [0xbb; 32],
                issued_at: start,
                epoch: 1,
                valid_from: start,
                valid_until: start.saturating_add(span),
            };
            let signed = if is_retain {
                issuer.retain_until([0xcc; 32], "scope-a", start.saturating_add(span), ctx)
            } else {
                issuer.verify_present(b"payload", [0xdd; 32], "scope-a", ctx)
            };
            let signed = match signed {
                Ok(r) => r,
                Err(e) => {
                    prop_assert!(false, "issue failed: {:?}", e);
                    return Ok(());
                }
            };
            let verified = match verify(&registry, &signed, start) {
                Ok(v) => v,
                Err(e) => {
                    prop_assert!(false, "verify failed: {:?}", e);
                    return Ok(());
                }
            };

            // Recording once succeeds; recording the identical receipt again is idempotent.
            prop_assert_eq!(ledger.record(verified.clone()), Ok(()));
            prop_assert_eq!(ledger.record(verified), Ok(()));
        }

        // Recording a different receipt under an existing id is refused.
        let conflict_ctx = ReceiptContext {
            receipt_id: first_id,
            recipient_key: [0xee; 32],
            issued_at: 20,
            epoch: 99,
            valid_from: 20,
            valid_until: 50,
        };
        let conflict_signed = match issuer.verify_present(b"other-bytes", [0x12; 32], "scope-b", conflict_ctx) {
            Ok(r) => r,
            Err(e) => {
                prop_assert!(false, "conflict issue failed: {:?}", e);
                return Ok(());
            }
        };
        let conflict_verified = match verify(&registry, &conflict_signed, 20) {
            Ok(v) => v,
            Err(e) => {
                prop_assert!(false, "conflict verify failed: {:?}", e);
                return Ok(());
            }
        };
        prop_assert_eq!(
            ledger.record(conflict_verified),
            Err(ReceiptError::DuplicateId(first_id))
        );

        let summary = ledger.summary_at(now);
        prop_assert_eq!(summary.total, ledger.len());
        prop_assert_eq!(
            summary.accepted + summary.retained_until + summary.verified_present,
            summary.total
        );
        prop_assert_eq!(summary.active_at_now, ledger.active_count_at(now));
        prop_assert!(summary.active_at_now + summary.expired_at_now <= summary.total);
        prop_assert_eq!(
            summary.retained_until,
            ledger.count_by_assertion(Assertion::RetainedUntil)
        );
        prop_assert_eq!(
            summary.verified_present,
            ledger.count_by_assertion(Assertion::VerifiedPresent)
        );

        // StoredUnverified is never accepted content.
        let obs = Holding::StoredUnverified(InventoryObservation {
            payload_digest: [0x77; 32],
            observed_at: now,
            location: "local-disk".to_owned(),
        });
        prop_assert!(!obs.admits_content());
    }
}
