//! Property-based tests for `b19_signed_receipt` canonical wire codec,
//! bounded retention policy, presence challenge verification, B05 binding
//! precedence, validity window checks, `Holding::admits_content`, and
//! `ReceiptLedger` observability.
//!
//! Refs #4406, #25105.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Holding, InventoryObservation, Issuer, RECEIPT_DOMAIN, ReceiptContext, ReceiptError,
    ReceiptLedger, SignedReceipt, check_presence, verify,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, payload_digest, sign_envelope,
};
use proptest::prelude::*;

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
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Wire encoding/decoding round-trips all three receipt kinds cleanly,
    /// rejects trailing bytes as `Malformed`, and rejects unknown kind tags
    /// (such as any fabricated `stored_unverified` tag) as `UnknownAssertion`.
    #[test]
    fn signed_receipt_wire_roundtrip_and_unknown_tag_rejection(
        issuer_seed in any::<[u8; 32]>(),
        sender_seed in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in 100u64..10_000,
        bad_tag in 4u8..=255,
    ) {
        prop_assume!(issuer_seed != sender_seed);
        let issuer_key = SigningKey::from_bytes(&issuer_seed);
        let sender_key = SigningKey::from_bytes(&sender_seed);
        let issuer = Issuer::new("issuer-a", issuer_key, policy_digest, 500);

        let mut scopes = BTreeSet::new();
        scopes.insert("fleet-1".to_owned());
        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "sender-a".to_owned(),
                verifying_key: sender_key.verifying_key().to_bytes(),
                scopes,
            }],
            FreshnessWindow {
                max_age: 1_000,
                max_future_skew: 10,
            },
        );

        let env = sign_envelope(&sender_key, "sender-a", "fleet-1", &content, [1u8; 32], issued_at);
        let (_, r_acc) = issuer
            .accept(
                &mut gate,
                IngressPath::Remote,
                &env,
                make_ctx([1u8; 32], recipient_key, issued_at, issued_at, issued_at + 100),
            )
            .unwrap();
        let r_ret = issuer
            .retain_until(
                payload_digest(&content),
                "fleet-1",
                issued_at + 200,
                make_ctx([2u8; 32], recipient_key, issued_at, issued_at, issued_at + 100),
            )
            .unwrap();
        let r_pres = issuer
            .verify_present(
                &content,
                challenge,
                "fleet-1",
                make_ctx([3u8; 32], recipient_key, issued_at, issued_at, issued_at + 100),
            )
            .unwrap();

        for receipt in [&r_acc, &r_ret, &r_pres] {
            let encoded = receipt.encode();
            prop_assert_eq!(SignedReceipt::decode(&encoded), Ok(receipt.clone()));

            let mut trailed = encoded.clone();
            trailed.push(0x00);
            prop_assert_eq!(SignedReceipt::decode(&trailed), Err(ReceiptError::Malformed));

            // Kind tag sits immediately after RECEIPT_DOMAIN (22 bytes) + receipt_id (32 bytes).
            let mut unknown = encoded;
            unknown[RECEIPT_DOMAIN.len() + 32] = bad_tag;
            prop_assert_eq!(
                SignedReceipt::decode(&unknown),
                Err(ReceiptError::UnknownAssertion(bad_tag))
            );
        }
    }

    /// `Issuer::retain_until` enforces `until > issued_at`, `until <= issued_at + max_retention`,
    /// and `valid_from <= valid_until`.
    #[test]
    fn issuer_retain_until_enforces_bounds_and_interval(
        issuer_seed in any::<[u8; 32]>(),
        digest in any::<[u8; 32]>(),
        issued_at in 100u64..10_000,
        max_retention in 10u64..500,
        extra in 1u64..100,
    ) {
        let issuer_key = SigningKey::from_bytes(&issuer_seed);
        let issuer = Issuer::new("issuer-a", issuer_key, [9u8; 32], max_retention);
        let ctx = make_ctx([10u8; 32], [20u8; 32], issued_at, issued_at, issued_at + 50);

        // Non-positive retention horizon -> InvalidInterval.
        prop_assert_eq!(
            issuer.retain_until(digest, "fleet-1", issued_at, ctx),
            Err(ReceiptError::InvalidInterval)
        );

        // Exceeds policy cap -> UnboundedRetention { cap }.
        let cap = issued_at.saturating_add(max_retention);
        prop_assert_eq!(
            issuer.retain_until(digest, "fleet-1", cap + extra, ctx),
            Err(ReceiptError::UnboundedRetention { cap })
        );

        // Inverted validity interval -> InvalidInterval.
        let bad_ctx = make_ctx([11u8; 32], [20u8; 32], issued_at, issued_at + 50, issued_at + 10);
        prop_assert_eq!(
            issuer.retain_until(digest, "fleet-1", cap, bad_ctx),
            Err(ReceiptError::InvalidInterval)
        );

        // Exact cap succeeds.
        prop_assert!(issuer.retain_until(digest, "fleet-1", cap, ctx).is_ok());
    }

    /// `verify_present` + `check_presence` bind both the challenge nonce and
    /// exact content bytes, refusing mutated content and non-presence receipts.
    #[test]
    fn issuer_verify_present_and_check_presence_bind_challenge_and_content(
        issuer_seed in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in 100u64..10_000,
    ) {
        let issuer_key = SigningKey::from_bytes(&issuer_seed);
        let issuer = Issuer::new("issuer-a", issuer_key, [7u8; 32], 500);
        let ctx = make_ctx([30u8; 32], [40u8; 32], issued_at, issued_at, issued_at + 100);

        let pres = issuer.verify_present(&content, challenge, "fleet-1", ctx).unwrap();
        prop_assert_eq!(check_presence(&pres.body, &content), Ok(()));

        // Flipping a byte in content breaks presence check.
        let mut altered = content.clone();
        altered[0] ^= 0xFF;
        prop_assert_eq!(check_presence(&pres.body, &altered), Err(ReceiptError::PresenceMismatch));

        // Non-presence receipt is rejected by check_presence.
        let ret = issuer
            .retain_until(payload_digest(&content), "fleet-1", issued_at + 50, ctx)
            .unwrap();
        prop_assert_eq!(check_presence(&ret.body, &content), Err(ReceiptError::PresenceMismatch));
    }

    /// `verify` checks signer key binding (B05) before signature verification,
    /// then enforces `NotYetValid` and `Expired` around `[valid_from, valid_until]`.
    #[test]
    fn verify_enforces_binding_before_signature_and_validity_window(
        issuer_seed in any::<[u8; 32]>(),
        digest in any::<[u8; 32]>(),
        valid_from in 100u64..10_000,
        span in 10u64..500,
    ) {
        let issuer_key = SigningKey::from_bytes(&issuer_seed);
        let issuer = Issuer::new("issuer-a", issuer_key, [5u8; 32], 1_000);
        let valid_until = valid_from + span;
        let ctx = make_ctx([50u8; 32], [60u8; 32], valid_from, valid_from, valid_until);
        let receipt = issuer.retain_until(digest, "fleet-1", valid_from + 100, ctx).unwrap();

        // Unbound key fails with Binding error (even if signature is also tampered).
        let empty_registry = BindingRegistry::new();
        let mut tampered = receipt.clone();
        tampered.signature[0] ^= 0xFF;
        prop_assert!(matches!(
            verify(&empty_registry, &tampered, valid_from),
            Err(ReceiptError::Binding(_))
        ));

        // Bind issuer key: tampered signature now fails with BadSignature.
        let mut registry = BindingRegistry::new();
        registry.bind("issuer-a", issuer.verifying_key()).unwrap();
        prop_assert_eq!(
            verify(&registry, &tampered, valid_from),
            Err(ReceiptError::BadSignature)
        );

        // Validity window boundaries.
        prop_assert_eq!(
            verify(&registry, &receipt, valid_from - 1),
            Err(ReceiptError::NotYetValid)
        );
        prop_assert_eq!(
            verify(&registry, &receipt, valid_until + 1),
            Err(ReceiptError::Expired)
        );
        let verified = verify(&registry, &receipt, valid_from).unwrap();
        prop_assert_eq!(verified.assertion(), Assertion::RetainedUntil);
        prop_assert!(verify(&registry, &receipt, valid_until).is_ok());
    }

    /// Only a verified `Accepted` receipt admits content (`Holding::admits_content`);
    /// `ReceiptLedger` enforces idempotency, rejects conflicting duplicate IDs,
    /// and reports accurate `summary_at` counts.
    #[test]
    fn holding_admits_content_and_receipt_ledger_idempotency_and_summary(
        issuer_seed in any::<[u8; 32]>(),
        sender_seed in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..32),
        t0 in 100u64..10_000,
    ) {
        prop_assume!(issuer_seed != sender_seed);
        let issuer_key = SigningKey::from_bytes(&issuer_seed);
        let sender_key = SigningKey::from_bytes(&sender_seed);
        let issuer = Issuer::new("issuer-a", issuer_key, [3u8; 32], 500);

        let mut registry = BindingRegistry::new();
        registry.bind("issuer-a", issuer.verifying_key()).unwrap();

        let mut scopes = BTreeSet::new();
        scopes.insert("fleet-1".to_owned());
        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "sender-a".to_owned(),
                verifying_key: sender_key.verifying_key().to_bytes(),
                scopes,
            }],
            FreshnessWindow {
                max_age: 1_000,
                max_future_skew: 10,
            },
        );

        let env = sign_envelope(&sender_key, "sender-a", "fleet-1", &content, [2u8; 32], t0);
        let (_, r_acc) = issuer
            .accept(
                &mut gate,
                IngressPath::Local,
                &env,
                make_ctx([1u8; 32], [9u8; 32], t0, t0, t0 + 50),
            )
            .unwrap();
        let r_ret = issuer
            .retain_until(
                payload_digest(&content),
                "fleet-1",
                t0 + 100,
                make_ctx([2u8; 32], [9u8; 32], t0, t0, t0 + 200),
            )
            .unwrap();
        let r_pres = issuer
            .verify_present(
                &content,
                [4u8; 32],
                "fleet-1",
                make_ctx([3u8; 32], [9u8; 32], t0, t0, t0 + 200),
            )
            .unwrap();
        // Conflicting receipt reusing receipt_id [2u8; 32]
        let r_conflict = issuer
            .retain_until(
                payload_digest(&content),
                "fleet-1",
                t0 + 120,
                make_ctx([2u8; 32], [9u8; 32], t0, t0, t0 + 200),
            )
            .unwrap();

        let v_acc = verify(&registry, &r_acc, t0).unwrap();
        let v_ret = verify(&registry, &r_ret, t0).unwrap();
        let v_pres = verify(&registry, &r_pres, t0).unwrap();
        let v_conflict = verify(&registry, &r_conflict, t0).unwrap();

        prop_assert!(Holding::Receipt(Box::new(v_acc.clone())).admits_content());
        prop_assert!(!Holding::Receipt(Box::new(v_ret.clone())).admits_content());
        prop_assert!(!Holding::Receipt(Box::new(v_pres.clone())).admits_content());
        // Hoisted out of prop_assert!: the macro stringifies its expression
        // into a format string, so struct-literal braces break compilation.
        let stored_unverified = Holding::StoredUnverified(InventoryObservation {
            payload_digest: payload_digest(&content),
            observed_at: t0,
            location: "disk-0".to_owned(),
        });
        prop_assert!(!stored_unverified.admits_content());

        let mut ledger = ReceiptLedger::new();
        prop_assert_eq!(ledger.record(v_acc.clone()), Ok(()));
        prop_assert_eq!(ledger.record(v_acc), Ok(())); // idempotent
        prop_assert_eq!(ledger.record(v_ret), Ok(()));
        prop_assert_eq!(ledger.record(v_pres), Ok(()));
        prop_assert_eq!(
            ledger.record(v_conflict),
            Err(ReceiptError::DuplicateId([2u8; 32]))
        );

        // At t0 + 100: r_acc (valid_until = t0 + 50) is expired; r_ret and r_pres are active.
        let summary = ledger.summary_at(t0 + 100);
        prop_assert_eq!(summary.total, 3);
        prop_assert_eq!(summary.accepted, 1);
        prop_assert_eq!(summary.retained_until, 1);
        prop_assert_eq!(summary.verified_present, 1);
        prop_assert_eq!(summary.active_at_now, 2);
        prop_assert_eq!(summary.expired_at_now, 1);
    }
}
