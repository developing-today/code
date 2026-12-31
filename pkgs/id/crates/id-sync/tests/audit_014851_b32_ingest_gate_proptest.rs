//! Property-based integration tests for [`id_sync::federation::slices::b32_ingest_gate`] (#10233).
//!
//! Run 93 audit (`seed b64e210e02eb195c`, `base_sha 3d776b3339b595df4bb447947f01c8af79a1463b`).
//! Verifies universal path invariance across all 5 `IngressPath` variants, strict 6-step
//! rejection precedence, all-or-nothing refusal state preservation, preimage tamper-sensitivity,
//! saturating `FreshnessWindow` boundaries, and replay idempotence.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    Admission, FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization,
    payload_digest, sign_envelope,
};
use proptest::prelude::*;

fn arb_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

fn gate_with_signer(
    key: &SigningKey,
    identity: &str,
    scopes: &[&str],
    freshness: FreshnessWindow,
) -> IngestGate {
    let auth = SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        scopes: scopes
            .iter()
            .map(|s| (*s).to_owned())
            .collect::<BTreeSet<_>>(),
    };
    IngestGate::new(vec![auth], freshness)
}

proptest! {
    #[test]
    fn prop_valid_envelope_admitted_identically_across_all_ingress_paths_and_replays_refused(
        secret in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in 100_u64..10_000,
        delta in 0_u64..60,
        path in arb_path(),
        replay_path in arb_path(),
    ) {
        let key = SigningKey::from_bytes(&secret);
        let freshness = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut gate = gate_with_signer(&key, "alice", &["world:alpha"], freshness);
        let env = sign_envelope(&key, "alice", "world:alpha", &payload, event_id, issued_at);
        let now = issued_at.saturating_add(delta);

        let admitted = gate.admit(path, &env, now);
        prop_assert_eq!(
            admitted,
            Ok(Admission {
                signer: "alice".to_owned(),
                scope: "world:alpha".to_owned(),
                event_id,
                path,
            })
        );
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&payload_digest(&payload)));

        // Re-submitting the same event_id on any path (even Local) must fail with Replay.
        let replay = gate.admit(replay_path, &env, now);
        prop_assert_eq!(&replay, &Err(RejectReason::Replay));
        prop_assert!(replay.unwrap_err().is_replay());
        prop_assert_eq!(gate.admitted_count(), 1);
    }

    #[test]
    fn prop_unsigned_and_unknown_signer_fail_closed_on_every_path(
        secret in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..32),
        path in arb_path(),
    ) {
        let key = SigningKey::from_bytes(&secret);
        let freshness = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut empty_gate = IngestGate::new(Vec::new(), freshness);
        let signed = sign_envelope(&key, "alice", "world:alpha", &payload, event_id, 500);

        // Empty signer table fails closed with UnknownSigner.
        prop_assert_eq!(
            empty_gate.admit(path, &signed, 500),
            Err(RejectReason::UnknownSigner)
        );
        prop_assert_eq!(empty_gate.admitted_count(), 0);
        prop_assert!(!empty_gate.is_admitted(&event_id));

        // Removing the signature fails at step 1 (Unsigned), even before signer lookup.
        let mut unsigned = signed;
        unsigned.signature = None;
        prop_assert_eq!(
            empty_gate.admit(path, &unsigned, 500),
            Err(RejectReason::Unsigned)
        );
        prop_assert_eq!(empty_gate.admitted_count(), 0);
    }

    #[test]
    fn prop_signer_mismatch_and_tampering_never_admit_or_mutate_state(
        secret in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..48),
        flip_byte in any::<u8>(),
        path in arb_path(),
    ) {
        let key = SigningKey::from_bytes(&secret);
        let freshness = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut gate = gate_with_signer(&key, "alice", &["world:alpha"], freshness);

        // Key is bound to "alice", but envelope claims "mallory" => SignerMismatch.
        let spoofed = sign_envelope(&key, "mallory", "world:alpha", &payload, event_id, 500);
        prop_assert_eq!(
            gate.admit(path, &spoofed, 500),
            Err(RejectReason::SignerMismatch {
                claimed: "mallory".to_owned(),
                bound_to: "alice".to_owned(),
            })
        );
        prop_assert_eq!(gate.admitted_count(), 0);

        // Flipping a bit in the payload after signing fails SemanticInvalid.
        let mut tampered_payload = sign_envelope(&key, "alice", "world:alpha", &payload, event_id, 500);
        tampered_payload.payload[0] ^= flip_byte.max(1);
        prop_assert_eq!(
            gate.admit(path, &tampered_payload, 500),
            Err(RejectReason::SemanticInvalid)
        );
        prop_assert_eq!(gate.admitted_count(), 0);

        // Mutating issued_at after signing invalidates the Ed25519 signature.
        let mut tampered_time = sign_envelope(&key, "alice", "world:alpha", &payload, event_id, 500);
        tampered_time.issued_at = 501;
        prop_assert_eq!(
            gate.admit(path, &tampered_time, 501),
            Err(RejectReason::InvalidSignature)
        );
        prop_assert_eq!(gate.admitted_count(), 0);
    }

    #[test]
    fn prop_unauthorized_scope_and_empty_payload_rejected_before_freshness(
        secret in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..32),
        path in arb_path(),
    ) {
        let key = SigningKey::from_bytes(&secret);
        let freshness = FreshnessWindow {
            max_age: 10,
            max_future_skew: 5,
        };
        let mut gate = gate_with_signer(&key, "alice", &["world:allowed"], freshness);

        // Empty payload fails SemanticInvalid even if scope is unauthorized and timestamp is stale.
        let empty_env = sign_envelope(&key, "alice", "world:forbidden", &[], event_id, 0);
        prop_assert_eq!(
            gate.admit(path, &empty_env, 10_000),
            Err(RejectReason::SemanticInvalid)
        );

        // Unauthorized scope fails NotAuthorized even if timestamp is stale.
        let unauth_env = sign_envelope(&key, "alice", "world:forbidden", &payload, event_id, 0);
        prop_assert_eq!(
            gate.admit(path, &unauth_env, 10_000),
            Err(RejectReason::NotAuthorized {
                scope: "world:forbidden".to_owned(),
            })
        );
        prop_assert_eq!(gate.admitted_count(), 0);
    }

    #[test]
    fn prop_freshness_window_matches_admit_stale_and_future_skew(
        secret in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        max_age in 0_u64..1_000,
        max_future_skew in 0_u64..1_000,
        issued_at in any::<u64>(),
        now in any::<u64>(),
        path in arb_path(),
    ) {
        let key = SigningKey::from_bytes(&secret);
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut gate = gate_with_signer(&key, "alice", &["world:alpha"], freshness);
        let env = sign_envelope(&key, "alice", "world:alpha", b"ok", event_id, issued_at);

        let res = gate.admit(path, &env, now);
        if issued_at > now.saturating_add(max_future_skew) {
            prop_assert!(!freshness.is_within(issued_at, now));
            prop_assert_eq!(&res, &Err(RejectReason::FutureSkew));
            prop_assert!(res.unwrap_err().is_freshness_error());
        } else if now > issued_at.saturating_add(max_age) {
            prop_assert!(!freshness.is_within(issued_at, now));
            prop_assert_eq!(&res, &Err(RejectReason::Stale));
            prop_assert!(res.unwrap_err().is_freshness_error());
        } else {
            prop_assert!(freshness.is_within(issued_at, now));
            prop_assert!(res.is_ok());
            prop_assert_eq!(gate.admitted_count(), 1);
        }
    }
}
