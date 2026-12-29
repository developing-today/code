//! Property-based audit tests for `id_sync::federation::slices::b19_signed_receipt`
//! (Run 70, Refs #4406).
//!
//! Covers canonical `SignedReceipt::encode`/`decode` roundtrips across all 3
//! `ReceiptClaim` variants, unknown tag rejection, `Issuer::accept` /
//! `retain_until` / `verify_present`, `check_presence`, `verify` interval &
//! signature checks, `Holding::admits_content` exclusivity, and `ReceiptLedger`
//! idempotency vs duplicate-id conflict.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Holding, InventoryObservation, Issuer, RECEIPT_DOMAIN, ReceiptBody, ReceiptClaim,
    ReceiptContext, ReceiptError, ReceiptLedger, SignedReceipt, check_presence, verify,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, payload_digest, sign_envelope,
};
use proptest::prelude::*;

fn arb_receipt_claim() -> impl Strategy<Value = ReceiptClaim> {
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_signed_receipt_encode_decode_roundtrip_and_unknown_tag(
        receipt_id in any::<[u8; 32]>(),
        claim in arb_receipt_claim(),
        payload_dig in any::<[u8; 32]>(),
        signer_key in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        issued_at in any::<u64>(),
        epoch in any::<u64>(),
        policy_digest in any::<[u8; 32]>(),
        valid_from in any::<u64>(),
        valid_until in any::<u64>(),
        signature in any::<[u8; 64]>(),
        bad_tag in prop_oneof![Just(0u8), 4u8..=255u8],
    ) {
        let body = ReceiptBody {
            receipt_id,
            claim,
            payload_digest: payload_dig,
            signer: "issuer-a".to_owned(),
            signer_key,
            recipient_key,
            scope: "scope-main".to_owned(),
            issued_at,
            epoch,
            policy_digest,
            valid_from,
            valid_until,
        };
        let receipt = SignedReceipt { body, signature };
        let encoded = receipt.encode();
        prop_assert!(encoded.starts_with(RECEIPT_DOMAIN));
        prop_assert_eq!(SignedReceipt::decode(&encoded), Ok(receipt));

        let mut with_trailing = encoded.clone();
        with_trailing.push(0xAA);
        prop_assert_eq!(SignedReceipt::decode(&with_trailing), Err(ReceiptError::Malformed));

        let mut bad_tag_bytes = encoded;
        let tag_idx = RECEIPT_DOMAIN.len() + 32;
        bad_tag_bytes[tag_idx] = bad_tag;
        prop_assert_eq!(
            SignedReceipt::decode(&bad_tag_bytes),
            Err(ReceiptError::UnknownAssertion(bad_tag))
        );
    }

    #[test]
    fn prop_issuer_verify_presence_holding_and_ledger_invariants(
        issuer_seed in any::<[u8; 32]>(),
        sender_seed in any::<[u8; 32]>(),
        content in proptest::collection::vec(any::<u8>(), 1..=64),
        challenge in any::<[u8; 32]>(),
        receipt_id1 in any::<[u8; 32]>(),
        receipt_id2 in any::<[u8; 32]>(),
        receipt_id3 in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        issued_at in 100u64..=5_000u64,
        max_retention in 10u64..=500u64,
    ) {
        prop_assume!(receipt_id1 != receipt_id2 && receipt_id2 != receipt_id3 && receipt_id1 != receipt_id3);
        let issuer_key = SigningKey::from_bytes(&issuer_seed);
        let sender_key = SigningKey::from_bytes(&sender_seed);
        let issuer_vk = issuer_key.verifying_key().to_bytes();
        let sender_vk = sender_key.verifying_key().to_bytes();
        prop_assume!(issuer_vk != sender_vk);

        let issuer = Issuer::new("issuer-a", issuer_key, [0x11; 32], max_retention);
        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind("issuer-a", issuer_vk).is_ok());

        let mut scopes = BTreeSet::new();
        scopes.insert("scope-main".to_owned());
        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "sender-a".to_owned(),
                verifying_key: sender_vk,
                scopes,
            }],
            FreshnessWindow {
                max_age: 100,
                max_future_skew: 10,
            },
        );
        let env = sign_envelope(&sender_key, "sender-a", "scope-main", &content, event_id, issued_at);
        let ctx1 = ReceiptContext {
            receipt_id: receipt_id1,
            recipient_key: sender_vk,
            issued_at,
            epoch: 1,
            valid_from: issued_at,
            valid_until: issued_at + 50,
        };

        // 1. Accepted receipt
        let (_adm, acc_rcpt) = match issuer.accept(&mut gate, IngressPath::Remote, &env, ctx1) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "accept failed: {:?}", err);
                return Ok(());
            }
        };
        prop_assert_eq!(verify(&registry, &acc_rcpt, issued_at - 1), Err(ReceiptError::NotYetValid));
        prop_assert_eq!(verify(&registry, &acc_rcpt, issued_at + 51), Err(ReceiptError::Expired));
        let v_acc = match verify(&registry, &acc_rcpt, issued_at) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "verify accepted failed: {:?}", err);
                return Ok(());
            }
        };
        prop_assert_eq!(v_acc.assertion(), Assertion::Accepted);
        prop_assert!(Holding::Receipt(Box::new(v_acc.clone())).admits_content());

        // 2. RetainedUntil receipt & cap enforcement
        let ctx2 = ReceiptContext { receipt_id: receipt_id2, ..ctx1 };
        prop_assert_eq!(
            issuer.retain_until(payload_digest(&content), "scope-main", issued_at, ctx2),
            Err(ReceiptError::InvalidInterval)
        );
        prop_assert_eq!(
            issuer.retain_until(
                payload_digest(&content),
                "scope-main",
                issued_at.saturating_add(max_retention) + 1,
                ctx2,
            ),
            Err(ReceiptError::UnboundedRetention {
                cap: issued_at.saturating_add(max_retention),
            })
        );
        let ret_rcpt = match issuer.retain_until(
            payload_digest(&content),
            "scope-main",
            issued_at + max_retention,
            ctx2,
        ) {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "retain_until failed: {:?}", err);
                return Ok(());
            }
        };
        let v_ret = match verify(&registry, &ret_rcpt, issued_at) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "verify retained failed: {:?}", err);
                return Ok(());
            }
        };
        prop_assert_eq!(v_ret.assertion(), Assertion::RetainedUntil);
        prop_assert!(!Holding::Receipt(Box::new(v_ret)).admits_content());

        // 3. VerifiedPresent receipt & check_presence
        let ctx3 = ReceiptContext { receipt_id: receipt_id3, ..ctx1 };
        let pres_rcpt = match issuer.verify_present(&content, challenge, "scope-main", ctx3) {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "verify_present failed: {:?}", err);
                return Ok(());
            }
        };
        prop_assert_eq!(check_presence(&pres_rcpt.body, &content), Ok(()));
        let mut mutated = content.clone();
        mutated[0] ^= 0xFF;
        prop_assert_eq!(check_presence(&pres_rcpt.body, &mutated), Err(ReceiptError::PresenceMismatch));
        if let Ok(v_pres) = verify(&registry, &pres_rcpt, issued_at) {
            prop_assert!(!Holding::Receipt(Box::new(v_pres)).admits_content());
        }

        // StoredUnverified never admits content
        let inv = InventoryObservation {
            payload_digest: payload_digest(&content),
            observed_at: issued_at,
            location: "disk".to_owned(),
        };
        prop_assert!(!Holding::StoredUnverified(inv).admits_content());

        // ReceiptLedger idempotency vs DuplicateId conflict
        let mut ledger = ReceiptLedger::new();
        prop_assert_eq!(ledger.record(v_acc.clone()), Ok(()));
        prop_assert_eq!(ledger.record(v_acc.clone()), Ok(()));
        let mut conflicting = v_acc;
        conflicting.receipt.body.epoch = conflicting.receipt.body.epoch.wrapping_add(1);
        prop_assert_eq!(ledger.record(conflicting), Err(ReceiptError::DuplicateId(receipt_id1)));
    }
}
