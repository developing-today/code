#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::federation::slices::b19_signed_receipt` (Run 108).
//!
//! Covers canonical wire round-trips across all three `ReceiptClaim` variants,
//! domain separation and malformed/unknown-tag rejection, `retain_until` policy cap
//! saturation, presence challenge binding, `verify` error precedence, `Holding::admits_content`
//! invariants, and `ReceiptLedger` idempotency and summary conservation.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::{BindingError, BindingRegistry};
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Holding, InventoryObservation, Issuer, PRESENCE_DOMAIN, RECEIPT_DOMAIN, ReceiptBody,
    ReceiptClaim, ReceiptContext, ReceiptError, ReceiptLedger, SignedReceipt, check_presence,
    presence_response, verify,
};
use id_sync::federation::slices::b32_ingest_gate::payload_digest;
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_bytes64() -> impl Strategy<Value = [u8; 64]> {
    (
        prop::array::uniform32(any::<u8>()),
        prop::array::uniform32(any::<u8>()),
    )
        .prop_map(|(lo, hi)| {
            let mut out = [0u8; 64];
            out[..32].copy_from_slice(&lo);
            out[32..].copy_from_slice(&hi);
            out
        })
}

fn arb_claim() -> impl Strategy<Value = ReceiptClaim> {
    prop_oneof![
        Just(ReceiptClaim::Accepted),
        any::<u64>().prop_map(|until| ReceiptClaim::RetainedUntil { until }),
        (arb_bytes32(), arb_bytes32()).prop_map(|(challenge, response)| {
            ReceiptClaim::VerifiedPresent {
                challenge,
                response,
            }
        }),
    ]
}

fn arb_receipt_body() -> impl Strategy<Value = ReceiptBody> {
    (
        arb_bytes32(),
        arb_claim(),
        arb_bytes32(),
        ".{0,48}",
        arb_bytes32(),
        arb_bytes32(),
        ".{0,48}",
        any::<u64>(),
        any::<u64>(),
        arb_bytes32(),
        any::<u64>(),
        any::<u64>(),
    )
        .prop_map(
            |(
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
            )| ReceiptBody {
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
            },
        )
}

fn make_ctx(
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn signed_receipt_encode_decode_roundtrip_all_claims(
        body in arb_receipt_body(),
        signature in arb_bytes64(),
    ) {
        let receipt = SignedReceipt { body, signature };
        let canonical = receipt.body.canonical_bytes();
        prop_assert!(canonical.starts_with(RECEIPT_DOMAIN));
        let encoded = receipt.encode();
        prop_assert_eq!(encoded.len(), canonical.len() + 64);
        prop_assert_eq!(&encoded[..canonical.len()], canonical.as_slice());
        prop_assert_eq!(&encoded[canonical.len()..], &signature);
        let decoded = SignedReceipt::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, receipt);
    }

    #[test]
    fn signed_receipt_decode_rejects_unknown_tags_truncation_trailing_and_bad_domain(
        body in arb_receipt_body(),
        signature in arb_bytes64(),
        bad_tag in prop_oneof![Just(0u8), 4u8..=u8::MAX],
        trailing in prop::collection::vec(any::<u8>(), 1..16),
        domain_idx in 0usize..RECEIPT_DOMAIN.len(),
        flip_mask in 1u8..=u8::MAX,
    ) {
        let receipt = SignedReceipt { body, signature };
        let encoded = receipt.encode();

        // Unknown assertion tag at offset RECEIPT_DOMAIN.len() + 32
        let mut with_bad_tag = encoded.clone();
        with_bad_tag[RECEIPT_DOMAIN.len() + 32] = bad_tag;
        prop_assert_eq!(
            SignedReceipt::decode(&with_bad_tag),
            Err(ReceiptError::UnknownAssertion(bad_tag))
        );

        // Trailing bytes rejected as Malformed
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(SignedReceipt::decode(&with_trailing), Err(ReceiptError::Malformed));

        // Corrupted domain prefix rejected as Malformed
        let mut with_bad_domain = encoded.clone();
        with_bad_domain[domain_idx] ^= flip_mask;
        prop_assert_eq!(SignedReceipt::decode(&with_bad_domain), Err(ReceiptError::Malformed));

        // Truncated wire frames rejected as Malformed (sample start, mid, len-1)
        for cut in [0usize, RECEIPT_DOMAIN.len().saturating_sub(1), encoded.len() / 2, encoded.len() - 1] {
            prop_assert_eq!(SignedReceipt::decode(&encoded[..cut]), Err(ReceiptError::Malformed));
        }
    }

    #[test]
    fn retain_until_policy_cap_saturation_and_verify_window(
        key_seed in arb_bytes32(),
        receipt_id in arb_bytes32(),
        digest in arb_bytes32(),
        recipient_key in arb_bytes32(),
        policy_digest in arb_bytes32(),
        issued_at in prop_oneof![any::<u64>(), (u64::MAX - 20)..=u64::MAX],
        max_retention in prop_oneof![0u64..1000, (u64::MAX - 20)..=u64::MAX],
        until in prop_oneof![any::<u64>(), (u64::MAX - 20)..=u64::MAX],
        vf in 0u64..10_000,
        vspan in 0u64..10_000,
        epoch in any::<u64>(),
    ) {
        let valid_from = vf;
        let valid_until = vf + vspan;
        let signing_key = SigningKey::from_bytes(&key_seed);
        let issuer = Issuer::new("node-a", signing_key, policy_digest, max_retention);
        let mut registry = BindingRegistry::new();
        registry.bind("node-a", issuer.verifying_key()).unwrap();

        let ctx = make_ctx(receipt_id, recipient_key, issued_at, epoch, valid_from, valid_until);
        let res = issuer.retain_until(digest, "scope-main", until, ctx);

        if until <= issued_at {
            prop_assert_eq!(res, Err(ReceiptError::InvalidInterval));
        } else {
            let cap = issued_at.saturating_add(max_retention);
            if until > cap {
                prop_assert_eq!(res, Err(ReceiptError::UnboundedRetention { cap }));
            } else {
                let signed = res.unwrap();
                prop_assert_eq!(signed.body.claim, ReceiptClaim::RetainedUntil { until });
                prop_assert_eq!(signed.body.claim.assertion(), Assertion::RetainedUntil);
                prop_assert!(signed.body.is_valid_at(valid_from));
                prop_assert!(signed.body.is_valid_at(valid_until));

                // Verify inside validity interval
                let verified = verify(&registry, &signed, valid_from).unwrap();
                prop_assert_eq!(verified.assertion(), Assertion::RetainedUntil);
                prop_assert!(verify(&registry, &signed, valid_until).is_ok());

                // Verify outside validity interval
                if valid_from > 0 {
                    prop_assert_eq!(verify(&registry, &signed, valid_from - 1), Err(ReceiptError::NotYetValid));
                }
                if valid_until < u64::MAX {
                    prop_assert_eq!(verify(&registry, &signed, valid_until + 1), Err(ReceiptError::Expired));
                }

                // RetainedUntil never admits content
                let holding = Holding::Receipt(Box::new(verified));
                prop_assert!(!holding.admits_content());
            }
        }
    }

    #[test]
    fn verify_present_and_check_presence_binding_invariants(
        key_seed in arb_bytes32(),
        receipt_id in arb_bytes32(),
        recipient_key in arb_bytes32(),
        policy_digest in arb_bytes32(),
        challenge in arb_bytes32(),
        content in prop::collection::vec(any::<u8>(), 0..128),
        extra_byte in any::<u8>(),
        flip_idx in 0usize..32,
        flip_mask in 1u8..=u8::MAX,
    ) {
        prop_assert!(!PRESENCE_DOMAIN.is_empty());
        let signing_key = SigningKey::from_bytes(&key_seed);
        let issuer = Issuer::new("node-p", signing_key, policy_digest, 100);
        let ctx = make_ctx(receipt_id, recipient_key, 10, 1, 10, 50);

        let signed = issuer.verify_present(&content, challenge, "scope-p", ctx).unwrap();
        prop_assert_eq!(signed.body.payload_digest, payload_digest(&content));
        prop_assert_eq!(check_presence(&signed.body, &content), Ok(()));

        // Appending a byte to content must fail presence check
        let mut altered_content = content.clone();
        altered_content.push(extra_byte);
        prop_assert_eq!(
            check_presence(&signed.body, &altered_content),
            Err(ReceiptError::PresenceMismatch)
        );

        // Mutating challenge in body must fail presence check
        let mut bad_challenge_body = signed.body.clone();
        if let ReceiptClaim::VerifiedPresent { challenge: ref mut c, .. } = bad_challenge_body.claim {
            c[flip_idx] ^= flip_mask;
        }
        prop_assert_eq!(
            check_presence(&bad_challenge_body, &content),
            Err(ReceiptError::PresenceMismatch)
        );

        // Mutating response in body must fail presence check
        let mut bad_response_body = signed.body.clone();
        if let ReceiptClaim::VerifiedPresent { response: ref mut r, .. } = bad_response_body.claim {
            r[flip_idx] ^= flip_mask;
        }
        prop_assert_eq!(
            check_presence(&bad_response_body, &content),
            Err(ReceiptError::PresenceMismatch)
        );

        // Determinism of presence_response
        prop_assert_eq!(
            presence_response(&challenge, &content),
            presence_response(&challenge, &content)
        );

        // Non-VerifiedPresent claims fail check_presence
        let mut accepted_body = signed.body.clone();
        accepted_body.claim = ReceiptClaim::Accepted;
        prop_assert_eq!(
            check_presence(&accepted_body, &content),
            Err(ReceiptError::PresenceMismatch)
        );
    }

    #[test]
    fn verify_error_precedence_and_stored_unverified_never_admits(
        key_seed in arb_bytes32(),
        receipt_id in arb_bytes32(),
        recipient_key in arb_bytes32(),
        policy_digest in arb_bytes32(),
        challenge in arb_bytes32(),
        content in prop::collection::vec(any::<u8>(), 0..32),
        sig_flip_idx in 0usize..64,
        sig_flip_mask in 1u8..=u8::MAX,
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let issuer = Issuer::new("node-v", signing_key, policy_digest, 100);
        let ctx = make_ctx(receipt_id, recipient_key, 100, 1, 100, 200);
        let signed = issuer.verify_present(&content, challenge, "scope-v", ctx).unwrap();

        // 1. InvalidInterval checked before binding/signature
        let mut bad_interval = signed.clone();
        bad_interval.body.valid_from = 201;
        bad_interval.body.valid_until = 200;
        let empty_registry = BindingRegistry::new();
        prop_assert_eq!(
            verify(&empty_registry, &bad_interval, 150),
            Err(ReceiptError::InvalidInterval)
        );

        // 2. Unbound key fails as Binding error even when signature is corrupted and now is expired
        let mut bad_sig = signed.clone();
        bad_sig.signature[sig_flip_idx] ^= sig_flip_mask;
        prop_assert!(
            matches!(
                verify(&empty_registry, &bad_sig, 999),
                Err(ReceiptError::Binding(BindingError::UnboundKey { .. }))
            ),
            "expected Binding UnboundKey"
        );

        // 3. Bound key with corrupted signature fails as BadSignature before NotYetValid/Expired
        let mut bound_registry = BindingRegistry::new();
        bound_registry.bind("node-v", issuer.verifying_key()).unwrap();
        prop_assert_eq!(
            verify(&bound_registry, &bad_sig, 50),
            Err(ReceiptError::BadSignature)
        );
        prop_assert_eq!(
            verify(&bound_registry, &bad_sig, 999),
            Err(ReceiptError::BadSignature)
        );

        // 4. StoredUnverified never admits content
        let obs = InventoryObservation {
            payload_digest: payload_digest(&content),
            observed_at: 120,
            location: "disk://local".to_owned(),
        };
        prop_assert!(!Holding::StoredUnverified(obs).admits_content());

        // 5. VerifiedPresent receipt does not admit content
        let verified = verify(&bound_registry, &signed, 150).unwrap();
        prop_assert!(!Holding::Receipt(Box::new(verified)).admits_content());
    }

    #[test]
    fn receipt_ledger_idempotency_duplicate_id_and_summary_conservation(
        key_seed in arb_bytes32(),
        policy_digest in arb_bytes32(),
        items in prop::collection::vec(
            (any::<bool>(), 10u64..200, 0u64..200, prop::collection::vec(any::<u8>(), 0..16)),
            0..12
        ),
        query_now in 0u64..450,
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let issuer = Issuer::new("node-l", signing_key, policy_digest, 500);
        let mut registry = BindingRegistry::new();
        registry.bind("node-l", issuer.verifying_key()).unwrap();

        let mut ledger = ReceiptLedger::new();
        prop_assert!(ledger.is_empty());

        for (idx, (is_retain, vf, span, content)) in items.iter().enumerate() {
            let mut rid = [0u8; 32];
            rid[0] = (idx as u8).wrapping_add(1);
            let vu = vf + span;
            let ctx = make_ctx(rid, [9u8; 32], 5, idx as u64, *vf, vu);
            let signed = if *is_retain {
                issuer.retain_until(payload_digest(content), "scope-l", 50, ctx).unwrap()
            } else {
                issuer.verify_present(content, rid, "scope-l", ctx).unwrap()
            };
            let verified = verify(&registry, &signed, *vf).unwrap();

            // First insert succeeds
            prop_assert_eq!(ledger.record(verified.clone()), Ok(()));
            // Exact duplicate is idempotent
            prop_assert_eq!(ledger.record(verified.clone()), Ok(()));
            prop_assert_eq!(ledger.get(&rid), Some(&verified));

            // Different receipt under same id is rejected as DuplicateId
            let alt_ctx = make_ctx(rid, [8u8; 32], 5, (idx as u64) + 100, *vf, vu);
            let alt_signed = issuer.verify_present(b"conflict-payload", [7u8; 32], "scope-l", alt_ctx).unwrap();
            let alt_verified = verify(&registry, &alt_signed, *vf).unwrap();
            if alt_verified.receipt != verified.receipt {
                prop_assert_eq!(ledger.record(alt_verified), Err(ReceiptError::DuplicateId(rid)));
                // Original entry remains untouched
                prop_assert_eq!(ledger.get(&rid), Some(&verified));
            }
        }

        let summary = ledger.summary_at(query_now);
        prop_assert_eq!(summary.total, ledger.len());
        prop_assert_eq!(summary.total, items.len());
        prop_assert_eq!(summary.accepted, ledger.count_by_assertion(Assertion::Accepted));
        prop_assert_eq!(summary.retained_until, ledger.count_by_assertion(Assertion::RetainedUntil));
        prop_assert_eq!(summary.verified_present, ledger.count_by_assertion(Assertion::VerifiedPresent));
        prop_assert_eq!(
            summary.accepted + summary.retained_until + summary.verified_present,
            summary.total
        );
        prop_assert_eq!(summary.active_at_now, ledger.active_count_at(query_now));
        prop_assert!(summary.active_at_now + summary.expired_at_now <= summary.total);
    }
}
