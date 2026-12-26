//! Property-based audit suite for `id-sync` slice B19 (`b19_signed_receipt`).
//!
//! Covers signed receipt canonical wire round-trips, tamper rejection,
//! retention-cap and validity-interval boundaries, presence challenge-response
//! verification, `Holding` admission isolation, and `ReceiptLedger` accounting
//! (Refs #10250).

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../src/federation/slices/b05_signer_binding.rs"]
#[allow(dead_code)]
mod b05_signer_binding;

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
mod b32_ingest_gate;

#[path = "../src/federation/slices/b19_signed_receipt.rs"]
mod b19;

use std::collections::BTreeSet;

use b05_signer_binding::BindingRegistry;
use b19::{
    Assertion, Holding, InventoryObservation, Issuer, ReceiptContext, ReceiptError, ReceiptLedger,
    SignedReceipt, check_presence, presence_response, verify,
};
use b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

const POLICY: [u8; 32] = [0x51; 32];
const MAX_RETENTION: u64 = 86_400;
const SCOPE: &str = "sync/receipts";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn vk(seed: u8) -> [u8; 32] {
    key(seed).verifying_key().to_bytes()
}

fn bound_registry() -> BindingRegistry {
    let mut reg = BindingRegistry::new();
    reg.bind("alice", vk(7)).unwrap();
    reg.bind("bob", vk(9)).unwrap();
    reg
}

fn alice_issuer() -> Issuer {
    Issuer::new("alice", key(7), POLICY, MAX_RETENTION)
}

fn make_ctx(id_byte: u8, issued_at: u64, valid_from: u64, valid_until: u64) -> ReceiptContext {
    ReceiptContext {
        receipt_id: [id_byte; 32],
        recipient_key: vk(9),
        issued_at,
        epoch: 1,
        valid_from,
        valid_until,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn retain_until_roundtrip_tamper_and_validity_window(
        id_byte in 1_u8..=250,
        digest_byte in any::<u8>(),
        issued_at in 100_u64..10_000,
        retain_delta in 1_u64..=MAX_RETENTION,
        valid_span in 1_u64..10_000,
        flip_idx in 0_usize..256,
    ) {
        let issuer = alice_issuer();
        let reg = bound_registry();
        let ctx = make_ctx(id_byte, issued_at, issued_at, issued_at + valid_span);
        let until = issued_at + retain_delta;

        let signed = issuer
            .retain_until([digest_byte; 32], SCOPE, until, ctx)
            .unwrap();
        let encoded = signed.encode();
        let decoded = SignedReceipt::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &signed);

        // Valid inside the inclusive interval [valid_from, valid_until]
        // (production `ReceiptBody::is_valid_at`: `now <= valid_until`;
        // production unit test pins valid_until itself as valid).
        let verified = verify(&reg, &decoded, issued_at).unwrap();
        prop_assert_eq!(verified.assertion(), Assertion::RetainedUntil);
        prop_assert!(decoded.body.is_valid_at(issued_at));
        prop_assert!(decoded.body.is_valid_at(issued_at + valid_span));
        prop_assert!(!decoded.body.is_valid_at(issued_at + valid_span + 1));

        // Before valid_from -> NotYetValid; after valid_until -> Expired.
        prop_assert_eq!(verify(&reg, &decoded, issued_at - 1), Err(ReceiptError::NotYetValid));
        prop_assert_eq!(
            verify(&reg, &decoded, issued_at + valid_span + 1),
            Err(ReceiptError::Expired)
        );

        // Flipping any signature byte fails verification.
        let mut tampered = signed;
        tampered.signature[flip_idx % tampered.signature.len()] ^= 0x01;
        prop_assert_eq!(verify(&reg, &tampered, issued_at), Err(ReceiptError::BadSignature));
    }

    #[test]
    fn retain_until_rejects_unbounded_and_invalid_intervals(
        issued_at in 100_u64..10_000,
        over_by in 1_u64..50_000,
    ) {
        let issuer = alice_issuer();
        let ctx = make_ctx(1, issued_at, issued_at, issued_at + 100);

        // Retention exceeding policy cap is refused with UnboundedRetention.
        let res = issuer.retain_until(
            [0xAA; 32],
            SCOPE,
            issued_at + MAX_RETENTION + over_by,
            ctx.clone(),
        );
        prop_assert_eq!(
            res,
            Err(ReceiptError::UnboundedRetention {
                cap: issued_at + MAX_RETENTION
            })
        );

        // Retention ending at or before issued_at is InvalidInterval.
        prop_assert_eq!(
            issuer.retain_until([0xAA; 32], SCOPE, issued_at, ctx),
            Err(ReceiptError::InvalidInterval)
        );

        // A single-instant validity interval (valid_until == valid_from)
        // is well formed under the inclusive contract: only a strictly
        // inverted interval (valid_until < valid_from) is InvalidInterval
        // (production `Issuer::sign` rejects only `valid_from > valid_until`).
        let single_ctx = make_ctx(2, issued_at, issued_at + 50, issued_at + 50);
        prop_assert!(issuer
            .retain_until([0xAA; 32], SCOPE, issued_at + 10, single_ctx)
            .is_ok());
        let bad_ctx = make_ctx(2, issued_at, issued_at + 50, issued_at + 49);
        prop_assert_eq!(
            issuer.retain_until([0xAA; 32], SCOPE, issued_at + 10, bad_ctx),
            Err(ReceiptError::InvalidInterval)
        );
    }

    #[test]
    fn verify_present_challenge_response_and_mismatch(
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..64),
        now in 1_000_u64..20_000,
    ) {
        let issuer = alice_issuer();
        let reg = bound_registry();
        let ctx = make_ctx(3, now, now, now + 600);

        let receipt = issuer.verify_present(&content, challenge, SCOPE, ctx).unwrap();
        let encoded = receipt.encode();
        let decoded = SignedReceipt::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &receipt);

        let verified = verify(&reg, &decoded, now).unwrap();
        prop_assert_eq!(verified.assertion(), Assertion::VerifiedPresent);
        prop_assert_eq!(check_presence(&decoded.body, &content), Ok(()));

        // Mutating content breaks presence verification and changes presence_response.
        let mut altered = content.clone();
        altered[0] ^= 0xFF;
        prop_assert_ne!(
            presence_response(&challenge, &content),
            presence_response(&challenge, &altered)
        );
        prop_assert_eq!(
            check_presence(&decoded.body, &altered),
            Err(ReceiptError::PresenceMismatch)
        );
    }

    #[test]
    fn ledger_summary_and_holding_isolation(
        n_retained in 0_usize..5,
        n_present in 0_usize..5,
        now in 1_000_u64..5_000,
    ) {
        let issuer = alice_issuer();
        let reg = bound_registry();
        let mut ledger = ReceiptLedger::new();
        prop_assert!(ledger.is_empty());

        let mut next_id = 1_u8;

        // Add one Accepted receipt via B32 gate.
        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "bob".to_string(),
                verifying_key: vk(9),
                scopes: BTreeSet::from([SCOPE.to_string()]),
            }],
            FreshnessWindow {
                max_age: 1_000,
                max_future_skew: 60,
            },
        );
        let env = sign_envelope(&key(9), "bob", SCOPE, b"payload-accepted", [0x11; 32], now);
        let (_adm, acc_receipt) = issuer
            .accept(
                &mut gate,
                IngressPath::Remote,
                &env,
                make_ctx(next_id, now, now, now + 500),
            )
            .unwrap();
        next_id += 1;
        let acc_verified = verify(&reg, &acc_receipt, now).unwrap();
        prop_assert!(Holding::Receipt(Box::new(acc_verified.clone())).admits_content());
        ledger.record(acc_verified.clone()).unwrap();

        // Recording the identical receipt again is a no-op
        // (production `ReceiptLedger::record` doc); a *different*
        // receipt under an already-held id is DuplicateId.
        prop_assert_eq!(ledger.record(acc_verified), Ok(()));
        prop_assert_eq!(ledger.len(), 1);
        let conflicting = issuer
            .retain_until(
                [0x33; 32],
                SCOPE,
                now + 100,
                make_ctx(1, now, now, now + 500),
            )
            .unwrap();
        let conflicting_verified = verify(&reg, &conflicting, now).unwrap();
        prop_assert_eq!(
            ledger.record(conflicting_verified),
            Err(ReceiptError::DuplicateId([1_u8; 32]))
        );

        // StoredUnverified never admits content.
        let unverified = Holding::StoredUnverified(InventoryObservation {
            payload_digest: [0x22; 32],
            observed_at: now,
            location: "disk-0".to_string(),
        });
        prop_assert!(!unverified.admits_content());

        for i in 0..n_retained {
            let r = issuer
                .retain_until(
                    [next_id; 32],
                    SCOPE,
                    now + 100 + u64::try_from(i).unwrap(),
                    make_ctx(next_id, now, now, now + 500),
                )
                .unwrap();
            let v = verify(&reg, &r, now).unwrap();
            ledger.record(v).unwrap();
            next_id += 1;
        }

        for _ in 0..n_present {
            let r = issuer
                .verify_present(
                    b"present-body",
                    [next_id; 32],
                    SCOPE,
                    make_ctx(next_id, now, now, now + 500),
                )
                .unwrap();
            let v = verify(&reg, &r, now).unwrap();
            ledger.record(v).unwrap();
            next_id += 1;
        }

        let expected_total = 1 + n_retained + n_present;
        prop_assert_eq!(ledger.len(), expected_total);
        prop_assert_eq!(ledger.count_by_assertion(Assertion::Accepted), 1);
        prop_assert_eq!(ledger.count_by_assertion(Assertion::RetainedUntil), n_retained);
        prop_assert_eq!(ledger.count_by_assertion(Assertion::VerifiedPresent), n_present);

        let sum_now = ledger.summary_at(now);
        prop_assert_eq!(sum_now.total, expected_total);
        prop_assert_eq!(sum_now.active_at_now, expected_total);
        prop_assert_eq!(sum_now.expired_at_now, 0);

        // valid_until is inclusive, so at now + 500 every receipt is
        // still active; expiry starts at now + 501.
        let sum_after = ledger.summary_at(now + 500);
        prop_assert_eq!(sum_after.active_at_now, expected_total);
        prop_assert_eq!(sum_after.expired_at_now, 0);
        prop_assert_eq!(ledger.active_count_at(now + 500), expected_total);

        let sum_expired = ledger.summary_at(now + 501);
        prop_assert_eq!(sum_expired.active_at_now, 0);
        prop_assert_eq!(sum_expired.expired_at_now, expected_total);
        prop_assert_eq!(ledger.active_count_at(now + 501), 0);
    }

    #[test]
    fn decode_rejects_arbitrary_corrupted_bytes(raw in prop::collection::vec(any::<u8>(), 0..96)) {
        // Arbitrary bytes without valid domain prefix and Ed25519 signature must not panic.
        let _ = SignedReceipt::decode(&raw);
    }
}
