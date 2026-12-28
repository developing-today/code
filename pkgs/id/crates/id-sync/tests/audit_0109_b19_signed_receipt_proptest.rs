//! Property-based and boundary tests for `federation::slices::b19_signed_receipt`.
//!
//! Verifies wire encode/decode round-trips across all three receipt assertions,
//! rejection of unknown assertion tags (including non-existent `stored_unverified`),
//! signer-binding-before-signature verification, validity interval checks,
//! retention caps, presence challenges, `Holding::admits_content`, and ledger
//! idempotency/conflict/summary invariants.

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

fn make_ctx(receipt_id: [u8; 32], recipient_key: [u8; 32], issued_at: u64) -> ReceiptContext {
    ReceiptContext {
        receipt_id,
        recipient_key,
        issued_at,
        epoch: 1,
        valid_from: issued_at,
        valid_until: issued_at.saturating_add(500),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn signed_receipt_roundtrip_and_unknown_tag_rejected(
        issuer_seed in any::<[u8; 32]>(),
        sender_seed in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in 100u64..100_000u64,
    ) {
        let issuer_sk = SigningKey::from_bytes(&issuer_seed);
        let sender_sk = SigningKey::from_bytes(&sender_seed);
        let issuer = Issuer::new("node-issuer", issuer_sk, policy_digest, 1_000);

        let mut scopes = BTreeSet::new();
        scopes.insert("sync:write".to_owned());
        let auth = SignerAuthorization {
            identity: "sender".to_owned(),
            verifying_key: sender_sk.verifying_key().to_bytes(),
            scopes,
        };
        let mut gate = IngestGate::new(
            vec![auth],
            FreshnessWindow { max_age: 600, max_future_skew: 60 },
        );
        let env = sign_envelope(&sender_sk, "sender", "sync:write", &content, [1u8; 32], issued_at);
        let acc = issuer.accept(&mut gate, IngressPath::Local, &env, make_ctx([10u8; 32], recipient_key, issued_at));
        prop_assert!(acc.is_ok());

        let ret = issuer.retain_until(
            payload_digest(&content),
            "sync:write",
            issued_at.saturating_add(200),
            make_ctx([11u8; 32], recipient_key, issued_at),
        );
        prop_assert!(ret.is_ok());

        let pres = issuer.verify_present(
            &content,
            challenge,
            "sync:write",
            make_ctx([12u8; 32], recipient_key, issued_at),
        );
        prop_assert!(pres.is_ok());

        if let (Ok((_, r_acc)), Ok(r_ret), Ok(r_pres)) = (acc, ret, pres) {
            for r in [&r_acc, &r_ret, &r_pres] {
                let encoded = r.encode();
                prop_assert_eq!(SignedReceipt::decode(&encoded), Ok(r.clone()));

                let mut trailing = encoded.clone();
                trailing.push(0x00);
                prop_assert_eq!(SignedReceipt::decode(&trailing), Err(ReceiptError::Malformed));
            }

            // Corrupt assertion kind tag to 0x04 -> UnknownAssertion(4).
            let mut bad_tag = r_acc.encode();
            let tag_idx = RECEIPT_DOMAIN.len() + 32;
            bad_tag[tag_idx] = 4;
            prop_assert_eq!(SignedReceipt::decode(&bad_tag), Err(ReceiptError::UnknownAssertion(4)));
        }
    }

    #[test]
    fn verify_enforces_binding_before_signature_and_validity_window(
        issuer_seed in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in 100u64..100_000u64,
    ) {
        let issuer_sk = SigningKey::from_bytes(&issuer_seed);
        let issuer_vk = issuer_sk.verifying_key().to_bytes();
        let issuer = Issuer::new("node-issuer", issuer_sk, policy_digest, 1_000);
        let ctx = make_ctx([20u8; 32], recipient_key, issued_at);

        let receipt = issuer.verify_present(&content, challenge, "sync:read", ctx);
        prop_assert!(receipt.is_ok());
        if let Ok(r) = receipt {
            let empty_reg = BindingRegistry::new();
            prop_assert!(matches!(verify(&empty_reg, &r, issued_at), Err(ReceiptError::Binding(_))));

            let mut reg = BindingRegistry::new();
            prop_assert!(reg.bind("node-issuer", issuer_vk).is_ok());

            prop_assert!(verify(&reg, &r, issued_at).is_ok());
            prop_assert_eq!(verify(&reg, &r, issued_at.saturating_sub(1)), Err(ReceiptError::NotYetValid));
            prop_assert_eq!(verify(&reg, &r, ctx.valid_until.saturating_add(1)), Err(ReceiptError::Expired));

            let mut bad_sig = r.clone();
            bad_sig.signature[0] ^= 0xFF;
            prop_assert_eq!(verify(&reg, &bad_sig, issued_at), Err(ReceiptError::BadSignature));

            prop_assert_eq!(check_presence(&r.body, &content), Ok(()));
            let mut mutated = content;
            mutated[0] ^= 0xFF;
            prop_assert_eq!(check_presence(&r.body, &mutated), Err(ReceiptError::PresenceMismatch));
        }
    }

    #[test]
    fn retention_cap_holding_admits_content_and_ledger_summary(
        issuer_seed in any::<[u8; 32]>(),
        sender_seed in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        issued_at in 100u64..100_000u64,
        max_retention in 50u64..1_000u64,
    ) {
        let issuer_sk = SigningKey::from_bytes(&issuer_seed);
        let issuer_vk = issuer_sk.verifying_key().to_bytes();
        let sender_sk = SigningKey::from_bytes(&sender_seed);
        let issuer = Issuer::new("node-issuer", issuer_sk, policy_digest, max_retention);

        let content = b"payload-bytes";
        let digest = payload_digest(content);
        let ctx_ret = make_ctx([31u8; 32], recipient_key, issued_at);

        // Retention <= issued_at is InvalidInterval; > cap is UnboundedRetention.
        prop_assert_eq!(
            issuer.retain_until(digest, "sync:write", issued_at, ctx_ret),
            Err(ReceiptError::InvalidInterval)
        );
        let cap = issued_at.saturating_add(max_retention);
        prop_assert_eq!(
            issuer.retain_until(digest, "sync:write", cap.saturating_add(1), ctx_ret),
            Err(ReceiptError::UnboundedRetention { cap })
        );

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.bind("node-issuer", issuer_vk).is_ok());

        let mut scopes = BTreeSet::new();
        scopes.insert("sync:write".to_owned());
        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "sender".to_owned(),
                verifying_key: sender_sk.verifying_key().to_bytes(),
                scopes,
            }],
            FreshnessWindow { max_age: 600, max_future_skew: 60 },
        );
        let env = sign_envelope(&sender_sk, "sender", "sync:write", content, [2u8; 32], issued_at);
        let acc = issuer.accept(&mut gate, IngressPath::Local, &env, make_ctx([30u8; 32], recipient_key, issued_at));
        let ret = issuer.retain_until(digest, "sync:write", cap, ctx_ret);
        let pres = issuer.verify_present(content, [9u8; 32], "sync:write", make_ctx([32u8; 32], recipient_key, issued_at));

        if let (Ok((_, r_acc)), Ok(r_ret), Ok(r_pres)) = (acc, ret, pres) {
            if let (Ok(v_acc), Ok(v_ret), Ok(v_pres)) = (
                verify(&reg, &r_acc, issued_at),
                verify(&reg, &r_ret, issued_at),
                verify(&reg, &r_pres, issued_at),
            ) {
                prop_assert!(Holding::Receipt(Box::new(v_acc.clone())).admits_content());
                prop_assert!(!Holding::Receipt(Box::new(v_ret.clone())).admits_content());
                prop_assert!(!Holding::Receipt(Box::new(v_pres.clone())).admits_content());
                let unverified = Holding::StoredUnverified(InventoryObservation {
                    payload_digest: digest,
                    observed_at: issued_at,
                    location: "disk".to_owned(),
                });
                prop_assert!(!unverified.admits_content());

                let mut ledger = ReceiptLedger::new();
                prop_assert!(ledger.is_empty());
                prop_assert_eq!(ledger.record(v_acc.clone()), Ok(()));
                // Idempotent duplicate record is Ok.
                prop_assert_eq!(ledger.record(v_acc), Ok(()));
                prop_assert_eq!(ledger.record(v_ret), Ok(()));
                prop_assert_eq!(ledger.record(v_pres), Ok(()));
                prop_assert_eq!(ledger.len(), 3);
                prop_assert_eq!(ledger.count_by_assertion(Assertion::Accepted), 1);
                prop_assert_eq!(ledger.count_by_assertion(Assertion::RetainedUntil), 1);
                prop_assert_eq!(ledger.count_by_assertion(Assertion::VerifiedPresent), 1);
                prop_assert_eq!(ledger.active_count_at(issued_at), 3);

                let summary = ledger.summary_at(issued_at);
                prop_assert_eq!(summary.total, 3);
                prop_assert_eq!(summary.accepted, 1);
                prop_assert_eq!(summary.retained_until, 1);
                prop_assert_eq!(summary.verified_present, 1);
                prop_assert_eq!(summary.active_at_now, 3);
                prop_assert_eq!(summary.expired_at_now, 0);

                // Conflicting receipt under held ID is rejected.
                let conflict_r = issuer.verify_present(content, [8u8; 32], "sync:write", make_ctx([32u8; 32], recipient_key, issued_at));
                if let Ok(cr) = conflict_r {
                    if let Ok(v_cr) = verify(&reg, &cr, issued_at) {
                        prop_assert_eq!(ledger.record(v_cr), Err(ReceiptError::DuplicateId([32u8; 32])));
                    }
                }
            } else {
                prop_assert!(false);
            }
        } else {
            prop_assert!(false);
        }
    }
}

#[test]
fn assertion_schema_names_are_distinct_and_non_empty() {
    let names: BTreeSet<&str> = Assertion::ALL.iter().map(|a| a.as_str()).collect();
    assert_eq!(names.len(), 3);
    assert!(names.contains("accepted"));
    assert!(names.contains("retained_until"));
    assert!(names.contains("verified_present"));
}
