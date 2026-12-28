//! Property-based invariants for `id_sync::federation::slices::b19_signed_receipt`
//! (Refs #10250, #9110, #4406).
//!
//! Strictly additive integration test suite with zero unwrap, expect, or panic
//! calls. Covers wire encode/decode round-trips, domain/tag/truncation rejection,
//! `Issuer::retain_until` policy caps, `Issuer::verify_present` and `check_presence`
//! binding, `verify` identity-before-signature and validity-interval checks,
//! `Holding::admits_content` separation from `stored_unverified`, and `ReceiptLedger`
//! idempotency, conflict rejection, and point-in-time summary accounting.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::{BindingError, BindingRegistry};
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Holding, InventoryObservation, Issuer, RECEIPT_DOMAIN, ReceiptBody, ReceiptClaim,
    ReceiptContext, ReceiptError, ReceiptLedger, SignedReceipt, check_presence, presence_response,
    verify,
};
use proptest::prelude::*;

fn arb_short_string() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop::sample::select(b"abcdefghijklmnopqrstuvwxyz0123456789._:/-".to_vec()),
        0..=32,
    )
    .prop_map(|bytes| String::from_utf8(bytes).unwrap_or_default())
}

fn arb_claim() -> impl Strategy<Value = ReceiptClaim> {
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

fn arb_receipt_body() -> impl Strategy<Value = ReceiptBody> {
    (
        any::<[u8; 32]>(),
        arb_claim(),
        any::<[u8; 32]>(),
        arb_short_string(),
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        arb_short_string(),
        any::<u64>(),
        any::<u64>(),
        any::<[u8; 32]>(),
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

fn expected_canonical_len(body: &ReceiptBody) -> usize {
    let claim_len = match body.claim {
        ReceiptClaim::Accepted => 1,
        ReceiptClaim::RetainedUntil { .. } => 1 + 8,
        ReceiptClaim::VerifiedPresent { .. } => 1 + 32 + 32,
    };
    RECEIPT_DOMAIN.len()
        + 32
        + claim_len
        + 32
        + 8
        + body.signer.len()
        + 32
        + 32
        + 8
        + body.scope.len()
        + 8
        + 8
        + 32
        + 8
        + 8
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_signed_receipt_wire_roundtrip_and_canonical_length(
        body in arb_receipt_body(),
        sig_lo in any::<[u8; 32]>(),
        sig_hi in any::<[u8; 32]>(),
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let mut signature = [0u8; 64];
        for (dst, src) in signature.iter_mut().zip(sig_lo.iter().chain(sig_hi.iter())) {
            *dst = *src;
        }

        let canonical = body.canonical_bytes();
        prop_assert!(canonical.starts_with(RECEIPT_DOMAIN));
        prop_assert_eq!(canonical.len(), expected_canonical_len(&body));

        let receipt = SignedReceipt { body, signature };
        let encoded = receipt.encode();
        prop_assert_eq!(encoded.len(), canonical.len() + 64);

        let decoded = SignedReceipt::decode(&encoded);
        prop_assert_eq!(decoded, Ok(receipt));

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(SignedReceipt::decode(&with_trailing), Err(ReceiptError::Malformed));
    }

    #[test]
    fn prop_wire_decode_rejects_unknown_tag_bad_domain_and_truncation(
        body in arb_receipt_body(),
        sig_byte in any::<u8>(),
        bad_tag in prop_oneof![Just(0u8), 4u8..=u8::MAX],
        domain_idx in 0usize..RECEIPT_DOMAIN.len(),
        trunc_step in 1usize..=64,
    ) {
        let receipt = SignedReceipt {
            body,
            signature: [sig_byte; 64],
        };
        let encoded = receipt.encode();

        let tag_offset = RECEIPT_DOMAIN.len() + 32;
        let mut wrong_tag = encoded.clone();
        if let Some(slot) = wrong_tag.get_mut(tag_offset) {
            *slot = bad_tag;
        }
        prop_assert_eq!(
            SignedReceipt::decode(&wrong_tag),
            Err(ReceiptError::UnknownAssertion(bad_tag))
        );

        let mut wrong_domain = encoded.clone();
        if let Some(slot) = wrong_domain.get_mut(domain_idx) {
            *slot ^= 0xFF;
        }
        prop_assert_eq!(SignedReceipt::decode(&wrong_domain), Err(ReceiptError::Malformed));

        let cut = encoded.len().saturating_sub(trunc_step);
        if let Some(truncated) = encoded.get(..cut) {
            prop_assert_eq!(SignedReceipt::decode(truncated), Err(ReceiptError::Malformed));
        }
    }

    #[test]
    fn prop_retain_until_enforces_interval_and_policy_cap(
        key_seed in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        issued_at in 1u64..1_000_000,
        max_retention in 1u64..500_000,
        delta in 1u64..500_000,
        valid_span in 0u64..500_000,
        scope in arb_short_string(),
    ) {
        let issuer = Issuer::new(
            "node-retention",
            SigningKey::from_bytes(&key_seed),
            policy_digest,
            max_retention,
        );
        let valid_from = issued_at;
        let valid_until = issued_at.saturating_add(valid_span);
        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at,
            epoch: 1,
            valid_from,
            valid_until,
        };

        // Retention ending at or before issue time is refused.
        prop_assert_eq!(
            issuer.retain_until(payload_digest, &scope, issued_at, ctx),
            Err(ReceiptError::InvalidInterval)
        );
        prop_assert_eq!(
            issuer.retain_until(payload_digest, &scope, issued_at.saturating_sub(1), ctx),
            Err(ReceiptError::InvalidInterval)
        );

        // Retention past policy cap is refused with the exact cap.
        let cap = issued_at.saturating_add(max_retention);
        let over_cap = cap.saturating_add(delta);
        if over_cap > cap {
            prop_assert_eq!(
                issuer.retain_until(payload_digest, &scope, over_cap, ctx),
                Err(ReceiptError::UnboundedRetention { cap })
            );
        }

        // Inverted validity interval is refused even when retention is within cap.
        let inverted_ctx = ReceiptContext {
            valid_from: valid_until.saturating_add(1),
            valid_until,
            ..ctx
        };
        let within_cap = issued_at.saturating_add(delta.min(max_retention));
        prop_assert_eq!(
            issuer.retain_until(payload_digest, &scope, within_cap, inverted_ctx),
            Err(ReceiptError::InvalidInterval)
        );

        // Valid retention succeeds and verifies at both validity endpoints.
        let receipt = issuer.retain_until(payload_digest, &scope, within_cap, ctx);
        prop_assert!(receipt.is_ok());
        if let Ok(signed) = receipt {
            prop_assert_eq!(signed.body.claim, ReceiptClaim::RetainedUntil { until: within_cap });
            let mut reg = BindingRegistry::new();
            prop_assert!(reg.bind("node-retention", issuer.verifying_key()).is_ok());
            prop_assert!(verify(&reg, &signed, valid_from).is_ok());
            prop_assert!(verify(&reg, &signed, valid_until).is_ok());
        }
    }

    #[test]
    fn prop_verify_present_and_check_presence_binding(
        key_seed in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..=128),
        flip_idx in 0usize..128,
        challenge_idx in 0usize..32,
        scope in arb_short_string(),
    ) {
        let issuer = Issuer::new(
            "node-present",
            SigningKey::from_bytes(&key_seed),
            policy_digest,
            100,
        );
        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at: 10,
            epoch: 2,
            valid_from: 10,
            valid_until: 50,
        };

        let issued = issuer.verify_present(&content, challenge, &scope, ctx);
        prop_assert!(issued.is_ok());
        if let Ok(signed) = issued {
            prop_assert_eq!(check_presence(&signed.body, &content), Ok(()));
            prop_assert_eq!(
                presence_response(&challenge, &content),
                presence_response(&challenge, &content)
            );

            // Mutating content fails presence check.
            let mut wrong_content = content.clone();
            let cidx = flip_idx % wrong_content.len();
            if let Some(byte) = wrong_content.get_mut(cidx) {
                *byte ^= 0x01;
            }
            prop_assert_eq!(
                check_presence(&signed.body, &wrong_content),
                Err(ReceiptError::PresenceMismatch)
            );

            // Mutating challenge in claim fails presence check.
            let mut mutated_body = signed.body.clone();
            if let ReceiptClaim::VerifiedPresent {
                challenge: ref mut ch,
                ..
            } = mutated_body.claim
                && let Some(byte) = ch.get_mut(challenge_idx)
            {
                *byte ^= 0x80;
            }
            prop_assert_eq!(
                check_presence(&mutated_body, &content),
                Err(ReceiptError::PresenceMismatch)
            );

            // Non-VerifiedPresent receipt fails presence check.
            let mut non_present = signed.body;
            non_present.claim = ReceiptClaim::Accepted;
            prop_assert_eq!(
                check_presence(&non_present, &content),
                Err(ReceiptError::PresenceMismatch)
            );
        }
    }

    #[test]
    fn prop_verify_enforces_binding_before_signature_and_validity_bounds(
        key_seed in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 0..=64),
        valid_from in 10u64..1_000_000,
        span in 0u64..100_000,
        sig_idx in 0usize..64,
    ) {
        let valid_until = valid_from.saturating_add(span);
        let issuer = Issuer::new(
            "alice",
            SigningKey::from_bytes(&key_seed),
            policy_digest,
            500,
        );
        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at: valid_from,
            epoch: 3,
            valid_from,
            valid_until,
        };
        let issued = issuer.verify_present(&content, challenge, "global", ctx);
        prop_assert!(issued.is_ok());
        let Ok(signed) = issued else {
            return Ok(());
        };

        // 1. An empty registry rejects the unbound signing key before checking its signature.
        let empty = BindingRegistry::new();
        prop_assert!(matches!(
            verify(&empty, &signed, valid_from),
            Err(ReceiptError::Binding(BindingError::UnboundKey { .. }))
        ), "expected UnboundKey for an unbound signing key");

        // 2. Key bound to another identity rejects as IdentityMismatch even with corrupted sig.
        let mut wrong_owner = BindingRegistry::new();
        prop_assert!(wrong_owner.bind("bob", issuer.verifying_key()).is_ok());
        let mut tampered = signed.clone();
        if let Some(byte) = tampered.signature.get_mut(sig_idx) {
            *byte ^= 0x01;
        }
        prop_assert!(matches!(
            verify(&wrong_owner, &tampered, valid_from),
            Err(ReceiptError::Binding(BindingError::IdentityMismatch { .. }))
        ), "expected IdentityMismatch for wrong owner");

        // 3. Properly bound key rejects corrupted signature as BadSignature.
        let mut good_reg = BindingRegistry::new();
        prop_assert!(good_reg.bind("alice", issuer.verifying_key()).is_ok());
        prop_assert_eq!(verify(&good_reg, &tampered, valid_from), Err(ReceiptError::BadSignature));

        // 4. Validity bounds enforced inclusively at [valid_from, valid_until].
        prop_assert_eq!(
            verify(&good_reg, &signed, valid_from.saturating_sub(1)),
            Err(ReceiptError::NotYetValid)
        );
        prop_assert_eq!(
            verify(&good_reg, &signed, valid_until.saturating_add(1)),
            Err(ReceiptError::Expired)
        );
        let ok_start = verify(&good_reg, &signed, valid_from);
        let ok_end = verify(&good_reg, &signed, valid_until);
        prop_assert!(ok_start.is_ok());
        prop_assert!(ok_end.is_ok());
    }

    #[test]
    fn prop_holding_admits_content_strict_separation(
        key_seed in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        observed_at in any::<u64>(),
        location in arb_short_string(),
    ) {
        let obs = Holding::StoredUnverified(InventoryObservation {
            payload_digest,
            observed_at,
            location,
        });
        prop_assert!(!obs.admits_content());

        let issuer = Issuer::new(
            "node-hold",
            SigningKey::from_bytes(&key_seed),
            [9u8; 32],
            500,
        );
        let mut reg = BindingRegistry::new();
        prop_assert!(reg.bind("node-hold", issuer.verifying_key()).is_ok());

        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at: 100,
            epoch: 1,
            valid_from: 100,
            valid_until: 200,
        };
        let retained = issuer.retain_until(payload_digest, "s", 150, ctx);
        prop_assert!(retained.is_ok());
        if let Ok(r) = retained {
            let verified = verify(&reg, &r, 120);
            prop_assert!(verified.is_ok());
            if let Ok(vr) = verified {
                prop_assert_eq!(vr.assertion(), Assertion::RetainedUntil);
                prop_assert!(!Holding::Receipt(Box::new(vr)).admits_content());
            }
        }

        let present = issuer.verify_present(b"payload", challenge, "s", ctx);
        prop_assert!(present.is_ok());
        if let Ok(r) = present {
            let verified = verify(&reg, &r, 120);
            prop_assert!(verified.is_ok());
            if let Ok(vr) = verified {
                prop_assert_eq!(vr.assertion(), Assertion::VerifiedPresent);
                prop_assert!(!Holding::Receipt(Box::new(vr)).admits_content());
            }
        }
    }

    #[test]
    fn prop_receipt_ledger_idempotent_and_conflict_rejecting(
        key_seed in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        payload_a in any::<[u8; 32]>(),
        payload_b in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
    ) {
        prop_assume!(payload_a != payload_b);
        let issuer = Issuer::new(
            "node-ledger",
            SigningKey::from_bytes(&key_seed),
            [7u8; 32],
            100,
        );
        let mut reg = BindingRegistry::new();
        prop_assert!(reg.bind("node-ledger", issuer.verifying_key()).is_ok());

        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at: 50,
            epoch: 1,
            valid_from: 50,
            valid_until: 150,
        };
        let r1 = issuer.retain_until(payload_a, "scope", 100, ctx);
        let r2 = issuer.retain_until(payload_b, "scope", 100, ctx);
        prop_assert!(r1.is_ok());
        prop_assert!(r2.is_ok());
        if let (Ok(s1), Ok(s2)) = (r1, r2) {
            let v1 = verify(&reg, &s1, 60);
            let v2 = verify(&reg, &s2, 60);
            prop_assert!(v1.is_ok());
            prop_assert!(v2.is_ok());
            if let (Ok(vr1), Ok(vr2)) = (v1, v2) {
                let mut ledger = ReceiptLedger::new();
                prop_assert!(ledger.is_empty());
                prop_assert_eq!(ledger.record(vr1.clone()), Ok(()));
                prop_assert_eq!(ledger.len(), 1);
                prop_assert!(!ledger.is_empty());

                // Idempotent re-record succeeds without growing the ledger.
                prop_assert_eq!(ledger.record(vr1.clone()), Ok(()));
                prop_assert_eq!(ledger.len(), 1);

                // Distinct receipt with identical id is refused and original is preserved.
                prop_assert_eq!(ledger.record(vr2), Err(ReceiptError::DuplicateId(receipt_id)));
                prop_assert_eq!(ledger.len(), 1);
                prop_assert_eq!(ledger.get(&receipt_id), Some(&vr1));
            }
        }
    }

    #[test]
    fn prop_receipt_ledger_summary_accounting_invariants(
        key_seed in any::<[u8; 32]>(),
        specs in prop::collection::vec((any::<bool>(), 0u64..100, 0u64..100), 0..=16),
        query_now in 0u64..250,
    ) {
        let issuer = Issuer::new(
            "node-summary",
            SigningKey::from_bytes(&key_seed),
            [3u8; 32],
            500,
        );
        let mut reg = BindingRegistry::new();
        prop_assert!(reg.bind("node-summary", issuer.verifying_key()).is_ok());

        let mut ledger = ReceiptLedger::new();
        let mut expected_not_yet_valid = 0usize;

        for (idx, (is_retain, valid_from, span)) in specs.into_iter().enumerate() {
            let valid_until = valid_from.saturating_add(span);
            let mut receipt_id = [0u8; 32];
            let idx_bytes = u64::try_from(idx).unwrap_or(u64::MAX).to_be_bytes();
            for (dst, src) in receipt_id.iter_mut().zip(idx_bytes) {
                *dst = src;
            }
            let ctx = ReceiptContext {
                receipt_id,
                recipient_key: [1u8; 32],
                issued_at: valid_from,
                epoch: 1,
                valid_from,
                valid_until,
            };
            let signed = if is_retain {
                issuer.retain_until([2u8; 32], "s", valid_from.saturating_add(10), ctx)
            } else {
                issuer.verify_present(b"data", [4u8; 32], "s", ctx)
            };
            prop_assert!(signed.is_ok());
            if let Ok(s) = signed {
                let verified = verify(&reg, &s, valid_from);
                prop_assert!(verified.is_ok());
                if let Ok(vr) = verified {
                    if query_now < valid_from {
                        expected_not_yet_valid = expected_not_yet_valid.saturating_add(1);
                    }
                    prop_assert_eq!(ledger.record(vr), Ok(()));
                }
            }
        }

        let summary = ledger.summary_at(query_now);
        prop_assert_eq!(summary.total, ledger.len());
        prop_assert_eq!(
            summary.accepted + summary.retained_until + summary.verified_present,
            summary.total
        );
        prop_assert_eq!(summary.accepted, ledger.count_by_assertion(Assertion::Accepted));
        prop_assert_eq!(
            summary.retained_until,
            ledger.count_by_assertion(Assertion::RetainedUntil)
        );
        prop_assert_eq!(
            summary.verified_present,
            ledger.count_by_assertion(Assertion::VerifiedPresent)
        );
        prop_assert_eq!(summary.active_at_now, ledger.active_count_at(query_now));
        prop_assert_eq!(
            summary.active_at_now + summary.expired_at_now + expected_not_yet_valid,
            summary.total
        );
    }
}
