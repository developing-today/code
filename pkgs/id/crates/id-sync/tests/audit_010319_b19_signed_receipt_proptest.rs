//! Property-based invariants for `federation::slices::b19_signed_receipt`.
//!
//! Covers canonical encode/decode round-trips across all three receipt kinds
//! (`accepted`, `retained_until`, `verified_present`), Ed25519 signature and
//! B05 signer-binding verification, validity window boundaries, presence
//! verification, `Holding::admits_content` separation from `stored_unverified`,
//! retention caps, wire corruption rejection, and `ReceiptLedger` accounting.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Holding, InventoryObservation, Issuer, ReceiptContext, ReceiptError, ReceiptLedger,
    SignedReceipt, check_presence, presence_response, verify,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, payload_digest, sign_envelope,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn signed_receipt_encode_decode_verify_and_ledger_invariants(
        seed in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        id_acc in any::<[u8; 32]>(),
        id_ret in any::<[u8; 32]>(),
        id_vp in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..128),
        issued_at in 100u64..10_000,
        valid_span in 1u64..500,
        max_retention in 50u64..500,
        retention_delta in 1u64..=50,
        epoch in any::<u64>(),
    ) {
        prop_assume!(id_acc != id_ret && id_ret != id_vp && id_acc != id_vp);

        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let signer = "node-alpha";
        let scope = "scope-main";

        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind(signer, vk).is_ok());

        let mut scopes = BTreeSet::new();
        scopes.insert(scope.to_owned());
        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: signer.to_owned(),
                verifying_key: vk,
                scopes,
            }],
            FreshnessWindow {
                max_age: 600,
                max_future_skew: 60,
            },
        );

        let issuer = Issuer::new(signer, sk.clone(), policy_digest, max_retention);
        prop_assert_eq!(issuer.verifying_key(), vk);

        let valid_from = issued_at;
        let valid_until = issued_at.saturating_add(valid_span);
        let ctx_acc = ReceiptContext {
            receipt_id: id_acc,
            recipient_key,
            issued_at,
            epoch,
            valid_from,
            valid_until,
        };
        let env = sign_envelope(&sk, signer, scope, &payload, event_id, issued_at);
        let acc_res = issuer.accept(&mut gate, IngressPath::Remote, &env, ctx_acc);
        prop_assert!(acc_res.is_ok());
        let Ok((admission, r_acc)) = acc_res else {
            return Ok(());
        };
        prop_assert_eq!(admission.scope, scope);

        let ctx_ret = ReceiptContext {
            receipt_id: id_ret,
            ..ctx_acc
        };
        let retain_until = issued_at.saturating_add(retention_delta);
        let ret_res = issuer.retain_until(payload_digest(&payload), scope, retain_until, ctx_ret);
        prop_assert!(ret_res.is_ok());
        let Ok(r_ret) = ret_res else {
            return Ok(());
        };

        let ctx_vp = ReceiptContext {
            receipt_id: id_vp,
            ..ctx_acc
        };
        let vp_res = issuer.verify_present(&payload, challenge, scope, ctx_vp);
        prop_assert!(vp_res.is_ok());
        let Ok(r_vp) = vp_res else {
            return Ok(());
        };

        for receipt in [&r_acc, &r_ret, &r_vp] {
            let encoded = receipt.encode();
            let decoded = SignedReceipt::decode(&encoded);
            prop_assert_eq!(decoded, Ok(receipt.clone()));

            prop_assert!(verify(&registry, receipt, valid_from).is_ok());
            prop_assert!(verify(&registry, receipt, valid_until).is_ok());
            prop_assert_eq!(
                verify(&registry, receipt, valid_from.saturating_sub(1)),
                Err(ReceiptError::NotYetValid)
            );
            prop_assert_eq!(
                verify(&registry, receipt, valid_until.saturating_add(1)),
                Err(ReceiptError::Expired)
            );

            let mut tampered = receipt.clone();
            tampered.signature[0] ^= 0xFF;
            prop_assert_eq!(
                verify(&registry, &tampered, valid_from),
                Err(ReceiptError::BadSignature)
            );

            let empty_reg = BindingRegistry::new();
            prop_assert!(matches!(
                verify(&empty_reg, receipt, valid_from),
                Err(ReceiptError::Binding(_))
            ), "expected Err(ReceiptError::Binding)");
        }

        prop_assert_eq!(check_presence(&r_vp.body, &payload), Ok(()));
        let mut altered = payload.clone();
        altered[0] ^= 0x01;
        prop_assert_eq!(
            check_presence(&r_vp.body, &altered),
            Err(ReceiptError::PresenceMismatch)
        );
        prop_assert_eq!(
            check_presence(&r_acc.body, &payload),
            Err(ReceiptError::PresenceMismatch)
        );

        let Ok(v_acc) = verify(&registry, &r_acc, valid_from) else {
            prop_assert!(false, "expected verified accepted receipt");
            return Ok(());
        };
        let Ok(v_ret) = verify(&registry, &r_ret, valid_from) else {
            prop_assert!(false, "expected verified retained_until receipt");
            return Ok(());
        };
        let Ok(v_vp) = verify(&registry, &r_vp, valid_from) else {
            prop_assert!(false, "expected verified verified_present receipt");
            return Ok(());
        };

        prop_assert!(Holding::Receipt(Box::new(v_acc.clone())).admits_content());
        prop_assert!(!Holding::Receipt(Box::new(v_ret.clone())).admits_content());
        prop_assert!(!Holding::Receipt(Box::new(v_vp.clone())).admits_content());
        prop_assert!(!Holding::StoredUnverified(InventoryObservation {
            payload_digest: payload_digest(&payload),
            observed_at: issued_at,
            location: "disk://local".to_owned(),
        })
        .admits_content(), "expected the asserted condition to hold");

        let mut ledger = ReceiptLedger::new();
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.record(v_acc.clone()), Ok(()));
        prop_assert_eq!(ledger.record(v_acc), Ok(()));
        prop_assert_eq!(ledger.record(v_ret.clone()), Ok(()));
        prop_assert_eq!(ledger.record(v_vp), Ok(()));
        prop_assert_eq!(ledger.len(), 3);
        prop_assert!(ledger.get(&id_acc).is_some());

        let mut conflicting = v_ret;
        conflicting.receipt.body.receipt_id = id_acc;
        prop_assert_eq!(ledger.record(conflicting), Err(ReceiptError::DuplicateId(id_acc)));

        let summary_active = ledger.summary_at(valid_from);
        prop_assert_eq!(summary_active.total, 3);
        prop_assert_eq!(summary_active.accepted, 1);
        prop_assert_eq!(summary_active.retained_until, 1);
        prop_assert_eq!(summary_active.verified_present, 1);
        prop_assert_eq!(summary_active.active_at_now, 3);
        prop_assert_eq!(summary_active.expired_at_now, 0);
        prop_assert_eq!(ledger.count_by_assertion(Assertion::Accepted), 1);
        prop_assert_eq!(ledger.active_count_at(valid_from), 3);

        let summary_expired = ledger.summary_at(valid_until.saturating_add(1));
        prop_assert_eq!(summary_expired.active_at_now, 0);
        prop_assert_eq!(summary_expired.expired_at_now, 3);
    }

    #[test]
    fn retention_bounds_and_wire_corruption_rejected(
        seed in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        digest in any::<[u8; 32]>(),
        issued_at in 50u64..10_000,
        max_retention in 10u64..500,
        excess in 1u64..100,
        bad_tag in 4u8..=255u8,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let issuer = Issuer::new("node-beta", sk, policy_digest, max_retention);
        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at,
            epoch: 1,
            valid_from: issued_at,
            valid_until: issued_at.saturating_add(10),
        };

        prop_assert_eq!(
            issuer.retain_until(digest, "s", issued_at, ctx),
            Err(ReceiptError::InvalidInterval)
        );
        let cap = issued_at.saturating_add(max_retention);
        prop_assert_eq!(
            issuer.retain_until(digest, "s", cap.saturating_add(excess), ctx),
            Err(ReceiptError::UnboundedRetention { cap })
        );

        let inverted = ReceiptContext {
            valid_from: issued_at.saturating_add(20),
            valid_until: issued_at.saturating_add(10),
            ..ctx
        };
        prop_assert_eq!(
            issuer.retain_until(digest, "s", issued_at.saturating_add(1), inverted),
            Err(ReceiptError::InvalidInterval)
        );

        let Ok(valid_receipt) = issuer.retain_until(digest, "s", issued_at.saturating_add(1), ctx)
        else {
            prop_assert!(false, "expected valid retention receipt");
            return Ok(());
        };
        let encoded = valid_receipt.encode();

        let mut trailing = encoded.clone();
        trailing.push(0);
        prop_assert_eq!(SignedReceipt::decode(&trailing), Err(ReceiptError::Malformed));

        let truncated = &encoded[..encoded.len().saturating_sub(1)];
        prop_assert_eq!(SignedReceipt::decode(truncated), Err(ReceiptError::Malformed));

        let mut bad_domain = encoded.clone();
        bad_domain[0] ^= 0xFF;
        prop_assert_eq!(SignedReceipt::decode(&bad_domain), Err(ReceiptError::Malformed));

        // Assertion tag sits right after RECEIPT_DOMAIN (22 bytes) + receipt_id (32 bytes) = index 54.
        let mut unknown_tag = encoded;
        unknown_tag[54] = bad_tag;
        prop_assert_eq!(
            SignedReceipt::decode(&unknown_tag),
            Err(ReceiptError::UnknownAssertion(bad_tag))
        );
    }
}

#[test]
fn assertion_all_and_empty_ledger_boundaries() {
    let names: Vec<&str> = Assertion::ALL.iter().map(|a| a.as_str()).collect();
    assert_eq!(
        names,
        vec!["accepted", "retained_until", "verified_present"]
    );

    let r1 = presence_response(&[1u8; 32], b"abc");
    let r2 = presence_response(&[1u8; 32], b"abc");
    let r3 = presence_response(&[2u8; 32], b"abc");
    assert_eq!(r1, r2);
    assert_ne!(r1, r3);

    let ledger = ReceiptLedger::new();
    let snap = ledger.summary_at(0);
    assert_eq!(snap.total, 0);
    assert_eq!(snap.active_at_now, 0);
    assert_eq!(snap.expired_at_now, 0);
}
