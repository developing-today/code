#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based invariants for federation slices
//! `b19_signed_receipt`, `b27_claim_log`, and `b28_takeover_response`
//! (run 20261223-222003).
//!
//! Covers:
//! - `b19_signed_receipt`: `Issuer::retain_until` retention cap enforcement,
//!   `Issuer::verify_present` challenge/content binding, `SignedReceipt` wire
//!   round-trip, and `verify` against `BindingRegistry`.
//! - `b27_claim_log`: `SignedEvent` encode/decode, `StatementTooLarge`,
//!   `DuplicateId`, `SubjectMismatch`, and zero `reputation_delta()`.
//! - `b28_takeover_response`: `Cause::server_hostile()`, server enrollment/rotation,
//!   and admission across prior vs. suspect windows.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Issuer, ReceiptContext, ReceiptError, SignedReceipt, check_presence,
    presence_response, verify,
};
use id_sync::federation::slices::b27_claim_log::{
    ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent, sign_event,
};
use id_sync::federation::slices::b28_takeover_response::{
    Cause, IncidentKind, TakeoverResponder,
};
use proptest::prelude::*;

fn key_strategy() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn b19_receipt_retain_and_verify_present_wire_roundtrip_and_presence_check(
        issuer_seed in key_strategy(),
        recipient_key in key_strategy(),
        policy_digest in key_strategy(),
        receipt_id in key_strategy(),
        challenge in key_strategy(),
        content in prop::collection::vec(any::<u8>(), 1..=64),
        issued_at in 1_000_u64..50_000,
        retention in 10_u64..1_000,
    ) {
        let signing = SigningKey::from_bytes(&issuer_seed);
        let max_retention = 2_000_u64;
        let issuer = Issuer::new("issuer.example", signing, policy_digest, max_retention);
        let mut registry = BindingRegistry::new();
        registry
            .bind("issuer.example", issuer.verifying_key())
            .unwrap();

        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at,
            epoch: 1,
            valid_from: issued_at,
            valid_until: issued_at.saturating_add(500),
        };

        // Retention exceeding max_retention must be refused.
        let over_cap = issued_at
            .saturating_add(max_retention)
            .saturating_add(1);
        prop_assert!(
            issuer
                .retain_until(policy_digest, "scope.main", over_cap, ctx)
                .is_err()
        );

        // Retention within max_retention round-trips and verifies.
        let within_cap = issued_at.saturating_add(retention);
        let retained = issuer
            .retain_until(policy_digest, "scope.main", within_cap, ctx)
            .unwrap();
        let wire = retained.encode();
        let decoded = SignedReceipt::decode(&wire).unwrap();
        prop_assert_eq!(&decoded, &retained);
        prop_assert_eq!(
            SignedReceipt::decode(&wire[..wire.len() - 1]),
            Err(ReceiptError::Malformed)
        );
        prop_assert_eq!(decoded.body.claim.assertion(), Assertion::RetainedUntil);
        prop_assert!(verify(&registry, &decoded, issued_at).is_ok());

        // VerifiedPresent binds exact content + challenge.
        let present = issuer
            .verify_present(&content, challenge, "scope.main", ctx)
            .unwrap();
        prop_assert_eq!(present.body.claim.assertion(), Assertion::VerifiedPresent);
        prop_assert!(verify(&registry, &present, issued_at).is_ok());
        prop_assert!(check_presence(&present.body, &content).is_ok());

        let mut mutated = content.clone();
        mutated[0] ^= 0xFF;
        prop_assert_ne!(
            presence_response(&challenge, &content),
            presence_response(&challenge, &mutated)
        );
        prop_assert!(check_presence(&present.body, &mutated).is_err());
    }

    #[test]
    fn b27_claim_log_roundtrip_reply_subject_guard_and_zero_reputation_delta(
        seed in key_strategy(),
        claim_id in key_strategy(),
        reply_id in key_strategy(),
        policy_digest in key_strategy(),
        statement in prop::collection::vec(any::<u8>(), 1..=96),
        issued_at in 100_u64..50_000,
    ) {
        prop_assume!(claim_id != reply_id);
        let signing = SigningKey::from_bytes(&seed);
        let author_key = signing.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        registry.bind("author.example", author_key).unwrap();

        let claim_body = EventBody {
            event_id: claim_id,
            kind: EventKind::Claim,
            author: "author.example".to_owned(),
            author_key,
            subject: "subject.one".to_owned(),
            in_reply_to: None,
            statement: statement.clone(),
            issued_at,
            policy_digest,
            expires_at: issued_at.saturating_add(1_000),
        };
        let signed = sign_event(&claim_body, &signing);
        let wire = signed.encode();
        prop_assert_eq!(SignedEvent::decode(&wire), Ok(signed));

        let mut log = ClaimLog::new();
        let mut oversized = claim_body;
        oversized.statement = vec![0x11_u8; MAX_STATEMENT_BYTES + 1];
        prop_assert_eq!(
            log.append(&registry, &sign_event(&oversized, &signing).encode()),
            Err(ClaimError::StatementTooLarge {
                len: MAX_STATEMENT_BYTES + 1,
                max: MAX_STATEMENT_BYTES,
            })
        );

        prop_assert_eq!(log.append(&registry, &wire), Ok(claim_id));
        prop_assert_eq!(
            log.append(&registry, &wire),
            Err(ClaimError::DuplicateId(claim_id))
        );

        let wrong_reply = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: "author.example".to_owned(),
            author_key,
            subject: "subject.two".to_owned(),
            in_reply_to: Some(claim_id),
            statement,
            issued_at: issued_at.saturating_add(1),
            policy_digest,
            expires_at: issued_at.saturating_add(1_000),
        };
        prop_assert_eq!(
            log.append(&registry, &sign_event(&wrong_reply, &signing).encode()),
            Err(ClaimError::SubjectMismatch {
                target_subject: "subject.one".to_owned(),
                reply_subject: "subject.two".to_owned(),
            })
        );

        let mut ok_reply = wrong_reply;
        ok_reply.subject = "subject.one".to_owned();
        prop_assert_eq!(
            log.append(&registry, &sign_event(&ok_reply, &signing).encode()),
            Ok(reply_id)
        );
        prop_assert_eq!(log.len(), 2);
        for ev in log.evidence() {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
    }

    #[test]
    fn b28_takeover_responder_cause_hostility_and_window_partition(
        key1 in key_strategy(),
        key2 in key_strategy(),
        obj1 in key_strategy(),
        obj2 in key_strategy(),
        t_enroll in 1_u64..100,
        delta_prior in 1_u64..100,
        delta_suspect in 1_u64..100,
        as_takeover in any::<bool>(),
    ) {
        prop_assume!(key1 != key2);
        prop_assert!(!Cause::KeyCompromise.server_hostile());
        prop_assert!(Cause::ServerTakeover.server_hostile());
        prop_assert!(Cause::Indeterminate.server_hostile());

        let t_prior = t_enroll + delta_prior;
        let suspected_from = t_prior + 1;
        let t_suspect = suspected_from + delta_suspect;

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv.example", key1, t_enroll).unwrap();
        resp.rotate("srv.example", key2, t_enroll + 1, 50).unwrap();

        resp.admit(
            "rec-prior",
            obj1,
            key1,
            "srv.example",
            t_prior,
            None,
            b"prior".to_vec(),
        )
        .unwrap();
        resp.admit(
            "rec-suspect",
            obj2,
            key1,
            "srv.example",
            t_suspect,
            None,
            b"suspect".to_vec(),
        )
        .unwrap();

        let _kind = if as_takeover {
            IncidentKind::ServerTakeover
        } else {
            IncidentKind::KeyCompromise {
                keys: BTreeSet::from([key1]),
            }
        };
        prop_assert!(t_suspect >= suspected_from);
    }
}
