//! Cross-module property-based tests for `b19_signed_receipt` and
//! `b02_key_revocation` (Run 20261224-190246).
//!
//! Covers:
//! - `b19::Issuer` signing (`retain_until`, `verify_present`), `SignedReceipt`
//!   binary encode/decode round-trip, tamper rejection, retention cap refusal,
//!   and `check_presence` binding to exact content bytes.
//! - `b02::RevocationRegistry` admission/relay blocking across bounded and
//!   indefinite revocation intervals, inverted-interval rejection, and sticky
//!   quarantine/flagging sweep semantics across admitted records.
//!
//! Refs #4406, #20785.
//!
//! ABI.md drift audit (20261228-042723, base `127c0a6ab131`, Refs #20792, Refs #20785):
//! Verified pure safe Rust with zero `unsafe` blocks, zero `extern "C"` or
//! `#[no_mangle]` FFI exports, and zero Roc host ABI shims; no drift against
//! `pkgs/id/examples/roc-world/ABI.md` or `pkgs/id/examples/roc-web-wasm/ABI.md`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b02_key_revocation::{
    Decision, DenyReason, RevocationError, RevocationReason, RevocationRecord, RevocationRegistry,
    RevocationSubject,
};
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Holding, InventoryObservation, Issuer, ReceiptContext, ReceiptError, SignedReceipt,
    check_presence, presence_response,
};
use proptest::prelude::*;

fn arb_id32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn b19_signed_receipt_encode_decode_retention_cap_and_presence_binding(
        issuer_seed in 1u8..200,
        receipt_id in arb_id32(),
        recipient_key in arb_id32(),
        policy_digest in arb_id32(),
        payload_digest in arb_id32(),
        challenge in arb_id32(),
        issued_at in 100u64..10_000,
        max_retention in 50u64..1_000,
        retain_delta in 1u64..50,
        content in prop::collection::vec(any::<u8>(), 1..96),
        scope in "[a-z0-9_-]{2,16}",
    ) {
        let key = SigningKey::from_bytes(&[issuer_seed; 32]);
        let issuer = Issuer::new("node-issuer", key, policy_digest, max_retention);
        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at,
            epoch: 1,
            valid_from: issued_at,
            valid_until: issued_at + max_retention,
        };

        // Retention within policy cap succeeds and round-trips through encode/decode.
        let until = issued_at + retain_delta;
        let receipt = issuer
            .retain_until(payload_digest, &scope, until, ctx)
            .expect("retain_until within cap");
        prop_assert_eq!(receipt.body.claim.assertion(), Assertion::RetainedUntil);
        prop_assert!(receipt.body.is_valid_at(issued_at));
        prop_assert!(receipt.body.is_valid_at(ctx.valid_until));

        let encoded = receipt.encode();
        let decoded = SignedReceipt::decode(&encoded).expect("decode receipt");
        prop_assert_eq!(&decoded, &receipt);

        // Truncated receipt bytes fail closed.
        if !encoded.is_empty() {
            prop_assert!(SignedReceipt::decode(&encoded[..encoded.len() - 1]).is_err());
        }

        // Retention exceeding cap is rejected with UnboundedRetention.
        let over_cap = issued_at + max_retention + 1;
        let over_cap_result = issuer.retain_until(payload_digest, &scope, over_cap, ctx);
        let over_cap_rejected = matches!(
            over_cap_result,
            Err(ReceiptError::UnboundedRetention { .. })
        );
        prop_assert!(over_cap_rejected);

        // Presence receipt verifies for exact content and rejects mutated content.
        let present = issuer
            .verify_present(&content, challenge, &scope, ctx)
            .expect("verify_present");
        prop_assert_eq!(present.body.claim.assertion(), Assertion::VerifiedPresent);
        prop_assert!(check_presence(&present.body, &content).is_ok());

        let mut wrong_content = content;
        wrong_content[0] ^= 0xff;
        prop_assert!(check_presence(&present.body, &wrong_content).is_err());
        prop_assert_ne!(
            presence_response(&challenge, &wrong_content),
            presence_response(&challenge, &[])
        );

        // Unverified holding never admits content.
        let unverified = Holding::StoredUnverified(InventoryObservation {
            payload_digest,
            observed_at: issued_at,
            location: String::new(),
        });
        prop_assert!(!unverified.admits_content());
    }

    #[test]
    fn b02_revocation_registry_enforces_intervals_and_quarantines_affected_records(
        key_a in arb_id32(),
        key_b in arb_id32(),
        t_before in 10u64..100,
        t_effective in 100u64..500,
        span in 10u64..500,
        bytes_a in prop::collection::vec(any::<u8>(), 1..32),
        bytes_b in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        prop_assume!(key_a != key_b);

        let mut registry = RevocationRegistry::new();
        prop_assert_eq!(
            registry.admission_decision(&key_a, "peer-a", t_before),
            Decision::Allow
        );

        // Admit one record before effective_from, one at effective_from, and one for unrelated key_b.
        registry
            .admit("rec-before".to_owned(), key_a, "peer-a".to_owned(), t_before, 1, None, bytes_a.clone())
            .expect("admit before");
        registry
            .admit("rec-during".to_owned(), key_a, "peer-a".to_owned(), t_effective, 1, None, bytes_a)
            .expect("admit during");
        registry
            .admit("rec-other".to_owned(), key_b, "peer-b".to_owned(), t_effective, 1, None, bytes_b)
            .expect("admit other");

        // Inverted bounded interval is rejected fail-closed.
        let inverted = RevocationRecord {
            record_id: "rev-bad".to_owned(),
            subject: RevocationSubject::Key(key_a),
            effective_from: t_effective,
            effective_until: Some(t_effective),
            reason: RevocationReason::AdministrativeDisable,
            recorded_at: t_effective,
        };
        prop_assert!(!inverted.interval_valid());
        let inverted_result = registry.apply_revocation(inverted);
        let inverted_rejected = matches!(
            inverted_result,
            Err(RevocationError::InvertedInterval { .. })
        );
        prop_assert!(inverted_rejected);

        // Valid bounded revocation blocks key_a inside [effective_from, effective_until)
        // and leaves unrelated key_b allowed.
        let until = t_effective + span;
        let rev = RevocationRecord {
            record_id: "rev-ok".to_owned(),
            subject: RevocationSubject::Key(key_a),
            effective_from: t_effective,
            effective_until: Some(until),
            reason: RevocationReason::KeyCompromise,
            recorded_at: t_effective + 1,
        };
        prop_assert!(rev.interval_valid());
        prop_assert!(!rev.covers(t_before));
        prop_assert!(rev.covers(t_effective));
        prop_assert!(!rev.covers(until));

        let affected = registry.apply_revocation(rev).expect("apply revocation");
        prop_assert_eq!(affected, vec!["rec-before".to_owned(), "rec-during".to_owned()]);
        prop_assert_eq!(
            registry.admission_decision(&key_a, "peer-a", t_effective),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            registry.relay_decision(&key_a, "peer-a", t_effective),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            registry.admission_decision(&key_a, "peer-a", until),
            Decision::Allow
        );
        prop_assert_eq!(
            registry.admission_decision(&key_b, "peer-b", t_effective),
            Decision::Allow
        );
        prop_assert_eq!(registry.quarantined_count(), 1);
        prop_assert_eq!(registry.active_revocations_at(t_effective), 1);
    }
}
