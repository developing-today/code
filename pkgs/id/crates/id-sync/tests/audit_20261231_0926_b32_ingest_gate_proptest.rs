//! Property-based tests for `id_sync::federation::slices::b32_ingest_gate`:
//! valid admission, replay detection, unsigned/unknown/mismatched/tampered signature
//! rejection, semantic payload validation, scope authorization, and freshness boundaries.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, payload_digest,
    sign_envelope,
};
use proptest::prelude::*;

fn make_gate(key: &SigningKey, max_age: u64, max_future_skew: u64) -> IngestGate {
    let signers = vec![SignerAuthorization {
        identity: "alice".to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        scopes: ["notes".to_owned()].into_iter().collect(),
    }];
    IngestGate::new(
        signers,
        FreshnessWindow {
            max_age,
            max_future_skew,
        },
    )
}

proptest! {
    #[test]
    fn admit_valid_envelope_records_digest_and_rejects_replay(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        now in 1_000u64..100_000u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut gate = make_gate(&key, 600, 30);
        prop_assert_eq!(gate.signer_count(), 1);
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));

        let env = sign_envelope(&key, "alice", "notes", &payload, event_id, now);
        let admission = gate.admit(IngressPath::Internal, &env, now).expect("valid admission");
        prop_assert_eq!(admission.event_id, event_id);
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&payload_digest(&payload)));

        // Re-submitting the same event id is rejected as Replay.
        let err = gate
            .admit(IngressPath::Internal, &env, now)
            .expect_err("replay rejected");
        prop_assert_eq!(&err, &RejectReason::Replay);
        prop_assert!(err.is_replay());
        prop_assert!(!err.is_freshness_error());
    }

    #[test]
    fn admit_rejects_unsigned_unknown_mismatch_tampered_and_scope_errors(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=48),
        now in 1_000u64..100_000u64,
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let mut gate = make_gate(&key_a, 600, 30);

        // Unsigned
        let mut unsigned = sign_envelope(&key_a, "alice", "notes", &payload, event_id, now);
        unsigned.signature = None;
        prop_assert_eq!(
            gate.admit(IngressPath::Internal, &unsigned, now).expect_err("unsigned"),
            RejectReason::Unsigned
        );

        // Unknown signer key
        let unknown = sign_envelope(&key_b, "bob", "notes", &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(IngressPath::Internal, &unknown, now).expect_err("unknown"),
            RejectReason::UnknownSigner
        );

        // Signer mismatch (bound key claims wrong identity)
        let mismatch = sign_envelope(&key_a, "mallory", "notes", &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(IngressPath::Internal, &mismatch, now).expect_err("mismatch"),
            RejectReason::SignerMismatch {
                claimed: "mallory".to_owned(),
                bound_to: "alice".to_owned(),
            }
        );

        // Invalid signature (flip one bit)
        let mut tampered = sign_envelope(&key_a, "alice", "notes", &payload, event_id, now);
        if let Some(ref mut sig) = tampered.signature {
            sig[0] ^= 0x01;
        }
        prop_assert_eq!(
            gate.admit(IngressPath::Internal, &tampered, now).expect_err("tampered"),
            RejectReason::InvalidSignature
        );

        // Semantic invalid (empty payload)
        let empty = sign_envelope(&key_a, "alice", "notes", &[], event_id, now);
        prop_assert_eq!(
            gate.admit(IngressPath::Internal, &empty, now).expect_err("empty"),
            RejectReason::SemanticInvalid
        );

        // Unauthorized scope
        let wrong_scope = sign_envelope(&key_a, "alice", "admin", &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(IngressPath::Internal, &wrong_scope, now).expect_err("scope"),
            RejectReason::NotAuthorized {
                scope: "admin".to_owned(),
            }
        );

        // No rejected attempt may leave state admitted.
        prop_assert_eq!(gate.admitted_count(), 0);
    }

    #[test]
    fn admit_enforces_stale_and_future_skew_freshness_boundaries(
        seed in any::<[u8; 32]>(),
        ev_stale in any::<[u8; 32]>(),
        ev_future in any::<[u8; 32]>(),
        max_age in 10u64..1_000u64,
        max_future_skew in 5u64..500u64,
        now in 2_000u64..100_000u64,
    ) {
        prop_assume!(ev_stale != ev_future);
        let key = SigningKey::from_bytes(&seed);
        let mut gate = make_gate(&key, max_age, max_future_skew);

        let stale_env = sign_envelope(&key, "alice", "notes", b"data", ev_stale, now - max_age - 1);
        let stale_err = gate
            .admit(IngressPath::Internal, &stale_env, now)
            .expect_err("stale rejected");
        prop_assert_eq!(&stale_err, &RejectReason::Stale);
        prop_assert!(stale_err.is_freshness_error());

        let future_env = sign_envelope(
            &key,
            "alice",
            "notes",
            b"data",
            ev_future,
            now + max_future_skew + 1,
        );
        let future_err = gate
            .admit(IngressPath::Internal, &future_env, now)
            .expect_err("future skew rejected");
        prop_assert_eq!(&future_err, &RejectReason::FutureSkew);
        prop_assert!(future_err.is_freshness_error());
        prop_assert_eq!(gate.admitted_count(), 0);
    }
}
