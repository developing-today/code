//! Property-based audit suite for `id_sync::federation::slices::b19_signed_receipt`
//! (Run 160, Refs #10250).
//!
//! Covers `SignedReceipt` wire round-trip and trailing/truncated/unknown-assertion
//! rejection, `Issuer::retain_until` interval and retention-cap enforcement, `verify`
//! validity-window and tamper resistance, `Issuer::verify_present` / `check_presence`,
//! `Holding::admits_content` rules across `Accepted` vs. `VerifiedPresent` vs.
//! `StoredUnverified`, and `ReceiptLedger` idempotence, duplicate-id refusal, and
//! observability summaries.

use std::collections::BTreeSet;

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Holding, InventoryObservation, Issuer, RECEIPT_DOMAIN, ReceiptContext, ReceiptError,
    ReceiptLedger, SignedReceipt, check_presence, verify,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, payload_digest,
};
use proptest::prelude::*;

fn make_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn bind_key(
    registry: &mut BindingRegistry,
    identity: &str,
    vk: [u8; 32],
) -> Result<(), TestCaseError> {
    registry
        .bind(identity, vk)
        .map_err(|err| TestCaseError::fail(format!("failed to bind {identity}: {err:?}")))
}

fn signed_envelope(
    key: &SigningKey,
    signer: &str,
    scope: &str,
    event_id: [u8; 32],
    issued_at: u64,
    payload: Vec<u8>,
) -> Envelope {
    let digest = payload_digest(&payload);
    let mut env = Envelope {
        signer: signer.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        signature: None,
        scope: scope.to_owned(),
        payload,
        payload_digest: digest,
        event_id,
        issued_at,
    };
    env.signature = Some(key.sign(&env.preimage()).to_bytes());
    env
}

proptest! {
    #[test]
    fn signed_receipt_wire_roundtrip_and_malformed_or_unknown_tag_rejection(
        issuer_seed in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..=64),
        scope in "[a-z0-9:/_-]{1,20}",
        issued_at in 10_u64..=100_000_u64,
        span in 1_u64..=5_000_u64,
        extra_byte in any::<u8>(),
        bad_tag in 4_u8..=u8::MAX,
    ) {
        let issuer = Issuer::new("node-issuer", make_key(issuer_seed), policy_digest, 10_000);
        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at,
            epoch: 3,
            valid_from: issued_at,
            valid_until: issued_at + span,
        };
        let receipt = issuer
            .verify_present(&content, challenge, &scope, ctx)
            .map_err(|err| TestCaseError::fail(format!("verify_present failed: {err:?}")))?;

        let wire = receipt.encode();
        prop_assert!(wire.starts_with(RECEIPT_DOMAIN));
        prop_assert_eq!(SignedReceipt::decode(&wire), Ok(receipt));

        let mut trailing = wire.clone();
        trailing.push(extra_byte);
        prop_assert_eq!(SignedReceipt::decode(&trailing), Err(ReceiptError::Malformed));

        prop_assert_eq!(
            SignedReceipt::decode(&wire[..wire.len() - 1]),
            Err(ReceiptError::Malformed)
        );

        let tag_pos = RECEIPT_DOMAIN.len() + 32;
        let mut bad_wire = wire;
        bad_wire[tag_pos] = bad_tag;
        prop_assert_eq!(
            SignedReceipt::decode(&bad_wire),
            Err(ReceiptError::UnknownAssertion(bad_tag))
        );
    }

    #[test]
    fn retain_until_enforces_cap_interval_and_verify_window_and_tamper_resistance(
        issuer_seed in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        digest in any::<[u8; 32]>(),
        issued_at in 10_u64..=100_000_u64,
        max_ret in 10_u64..=5_000_u64,
        ret_offset in 1_u64..=5_000_u64,
    ) {
        let key = make_key(issuer_seed);
        let vk = key.verifying_key().to_bytes();
        let issuer = Issuer::new("node-retainer", key, policy_digest, max_ret);

        let mut registry = BindingRegistry::new();
        bind_key(&mut registry, "node-retainer", vk)?;

        let valid_from = issued_at;
        let valid_until = issued_at + 100;
        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at,
            epoch: 1,
            valid_from,
            valid_until,
        };

        // until <= issued_at must fail with InvalidInterval.
        prop_assert_eq!(
            issuer.retain_until(digest, "scope:ret", issued_at, ctx),
            Err(ReceiptError::InvalidInterval)
        );

        // until > issued_at + max_ret must fail with UnboundedRetention.
        let cap = issued_at.saturating_add(max_ret);
        prop_assert_eq!(
            issuer.retain_until(digest, "scope:ret", cap + 1, ctx),
            Err(ReceiptError::UnboundedRetention { cap })
        );

        // Valid until inside (issued_at, cap].
        let until = issued_at + ((ret_offset - 1) % max_ret) + 1;
        let signed = issuer
            .retain_until(digest, "scope:ret", until, ctx)
            .map_err(|err| TestCaseError::fail(format!("retain_until failed: {err:?}")))?;

        prop_assert!(verify(&registry, &signed, valid_from).is_ok());
        prop_assert!(verify(&registry, &signed, valid_until).is_ok());
        prop_assert_eq!(
            verify(&registry, &signed, valid_from - 1),
            Err(ReceiptError::NotYetValid)
        );
        prop_assert_eq!(
            verify(&registry, &signed, valid_until + 1),
            Err(ReceiptError::Expired)
        );

        let mut tampered = signed;
        tampered.signature[0] ^= 0xFF;
        prop_assert_eq!(
            verify(&registry, &tampered, valid_from),
            Err(ReceiptError::BadSignature)
        );
    }

    #[test]
    fn presence_check_holding_admission_and_ledger_invariants(
        issuer_seed in any::<[u8; 32]>(),
        producer_seed in any::<[u8; 32]>(),
        id_accept in any::<[u8; 32]>(),
        id_present in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..=48),
    ) {
        prop_assume!(id_accept != id_present);
        let issuer_key = make_key(issuer_seed);
        let issuer_vk = issuer_key.verifying_key().to_bytes();
        let prod_key = make_key(producer_seed);
        let prod_vk = prod_key.verifying_key().to_bytes();

        let issuer = Issuer::new("node-gate", issuer_key, policy_digest, 500);
        let mut registry = BindingRegistry::new();
        bind_key(&mut registry, "node-gate", issuer_vk)?;

        let mut scopes = BTreeSet::new();
        scopes.insert("scope:data".to_owned());
        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "producer".to_owned(),
                verifying_key: prod_vk,
                scopes,
            }],
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 10,
            },
        );

        let env = signed_envelope(&prod_key, "producer", "scope:data", event_id, 100, content.clone());
        let ctx_accept = ReceiptContext {
            receipt_id: id_accept,
            recipient_key: prod_vk,
            issued_at: 100,
            epoch: 1,
            valid_from: 100,
            valid_until: 200,
        };
        let (_adm, r_accept) = issuer
            .accept(&mut gate, IngressPath::Remote, &env, ctx_accept)
            .map_err(|err| TestCaseError::fail(format!("issuer.accept failed: {err:?}")))?;
        let v_accept = verify(&registry, &r_accept, 150)
            .map_err(|err| TestCaseError::fail(format!("verify accepted failed: {err:?}")))?;

        let ctx_present = ReceiptContext {
            receipt_id: id_present,
            recipient_key: prod_vk,
            issued_at: 100,
            epoch: 1,
            valid_from: 100,
            valid_until: 120,
        };
        let r_present = issuer
            .verify_present(&content, challenge, "scope:data", ctx_present)
            .map_err(|err| TestCaseError::fail(format!("verify_present failed: {err:?}")))?;
        prop_assert_eq!(check_presence(&r_present.body, &content), Ok(()));
        let mut altered = content.clone();
        altered[0] ^= 0x01;
        prop_assert_eq!(
            check_presence(&r_present.body, &altered),
            Err(ReceiptError::PresenceMismatch)
        );
        let v_present = verify(&registry, &r_present, 110)
            .map_err(|err| TestCaseError::fail(format!("verify present failed: {err:?}")))?;

        // Holding admission: only VerifiedReceipt(Accepted) admits content.
        prop_assert!(Holding::Receipt(Box::new(v_accept.clone())).admits_content());
        prop_assert!(!Holding::Receipt(Box::new(v_present.clone())).admits_content());
        prop_assert!(!Holding::StoredUnverified(InventoryObservation {
            payload_digest: payload_digest(&content),
            observed_at: 100,
            location: "disk://blob".to_owned(),
        })
        .admits_content(), "stored-unverified holding must not admit content");

        // ReceiptLedger idempotence, duplicate-id conflict, and summary_at consistency.
        let mut ledger = ReceiptLedger::new();
        prop_assert_eq!(ledger.record(v_accept.clone()), Ok(()));
        prop_assert_eq!(ledger.record(v_accept.clone()), Ok(()));
        prop_assert_eq!(ledger.record(v_present), Ok(()));
        prop_assert_eq!(ledger.len(), 2);

        // Conflicting receipt under same receipt_id must fail with DuplicateId.
        let mut conflicting = v_accept;
        conflicting.receipt.body.epoch = conflicting.receipt.body.epoch.wrapping_add(1);
        prop_assert_eq!(
            ledger.record(conflicting),
            Err(ReceiptError::DuplicateId(id_accept))
        );

        let snap = ledger.summary_at(150);
        prop_assert_eq!(snap.total, 2);
        prop_assert_eq!(snap.accepted, 1);
        prop_assert_eq!(snap.retained_until, 0);
        prop_assert_eq!(snap.verified_present, 1);
        prop_assert_eq!(snap.active_at_now, 1);
        prop_assert_eq!(snap.expired_at_now, 1);
        prop_assert_eq!(ledger.active_count_at(150), snap.active_at_now);
        prop_assert_eq!(ledger.count_by_assertion(Assertion::Accepted), 1);
        prop_assert_eq!(ledger.count_by_assertion(Assertion::VerifiedPresent), 1);
    }
}
