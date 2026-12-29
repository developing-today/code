#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_sync::federation::slices::b32_ingest_gate`.
//!
//! Covers path-independent universal admission across all `IngressPath` variants,
//! ordered fail-closed rejection (`Unsigned`, `UnknownSigner`, `SignerMismatch`,
//! `InvalidSignature`, `SemanticInvalid`, `NotAuthorized`, `FutureSkew`, `Stale`,
//! `Replay`), saturating `FreshnessWindow::is_within` boundaries, and replay
//! ledger integrity.
//!
//! Refs #4406, #20785.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    EventId, FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization,
    payload_digest, sign_envelope,
};
use proptest::prelude::*;

fn arb_path() -> impl Strategy<Value = IngressPath> {
    prop::sample::select(&IngressPath::ALL[..])
}

fn arb_time() -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(0u64),
        Just(1u64),
        Just(u64::MAX - 1),
        Just(u64::MAX),
        any::<u64>(),
    ]
}

fn make_auth(key: &SigningKey, identity: &str, scopes: &[&str]) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        scopes: scopes
            .iter()
            .map(|s| (*s).to_owned())
            .collect::<BTreeSet<_>>(),
    }
}

proptest! {
    #[test]
    fn prop_valid_signed_envelope_admits_once_on_every_ingress_path_then_replays(
        seed in any::<[u8; 32]>(),
        event_id in any::<EventId>(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        scope in "[a-z0-9:/_-]{1,16}",
        signer in "[a-z0-9_-]{1,16}",
        issued_at in 100u64..=100_000,
        path_a in arb_path(),
        path_b in arb_path(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let window = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let auth = make_auth(&key, &signer, &[scope.as_str()]);
        let mut gate = IngestGate::new(vec![auth], window);
        prop_assert_eq!(gate.signer_count(), 1);
        prop_assert_eq!(gate.freshness(), window);
        prop_assert_eq!(gate.admitted_count(), 0);

        let env = sign_envelope(&key, &signer, &scope, &payload, event_id, issued_at);
        let admission = gate.admit(path_a, &env, issued_at).unwrap();
        prop_assert_eq!(admission.signer, signer);
        prop_assert_eq!(admission.scope, scope);
        prop_assert_eq!(admission.event_id, event_id);
        prop_assert_eq!(admission.path, path_a);
        prop_assert!(!path_a.as_str().is_empty());

        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&payload_digest(&payload)));

        // Re-presenting on any ingress path fails closed with Replay.
        let err = gate.admit(path_b, &env, issued_at).unwrap_err();
        prop_assert_eq!(&err, &RejectReason::Replay);
        prop_assert!(err.is_replay());
        prop_assert!(!err.is_freshness_error());
        prop_assert_eq!(gate.admitted_count(), 1);
    }

    #[test]
    fn prop_ordered_rejection_guards_never_admit_or_mutate_state(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        event_id in any::<EventId>(),
        payload in prop::collection::vec(any::<u8>(), 1..=32),
        path in arb_path(),
        flip_idx in 0usize..64,
        flip_mask in 1u8..=255u8,
    ) {
        prop_assume!(seed != other_seed);
        let key = SigningKey::from_bytes(&seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let window = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut gate = IngestGate::new(vec![make_auth(&key, "alice", &["allowed"])], window);

        // 1. Unsigned
        let mut unsigned = sign_envelope(&key, "alice", "allowed", &payload, event_id, 1_000);
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, 1_000), Err(RejectReason::Unsigned));

        // 2. UnknownSigner
        let unknown = sign_envelope(&other_key, "alice", "allowed", &payload, event_id, 1_000);
        prop_assert_eq!(gate.admit(path, &unknown, 1_000), Err(RejectReason::UnknownSigner));

        // 3. SignerMismatch
        let mismatch = sign_envelope(&key, "bob", "allowed", &payload, event_id, 1_000);
        prop_assert_eq!(
            gate.admit(path, &mismatch, 1_000),
            Err(RejectReason::SignerMismatch {
                claimed: "bob".to_owned(),
                bound_to: "alice".to_owned(),
            })
        );

        // 4. InvalidSignature
        let mut bad_sig = sign_envelope(&key, "alice", "allowed", &payload, event_id, 1_000);
        let mut sig_bytes = bad_sig.signature.unwrap();
        sig_bytes[flip_idx] ^= flip_mask;
        bad_sig.signature = Some(sig_bytes);
        prop_assert_eq!(gate.admit(path, &bad_sig, 1_000), Err(RejectReason::InvalidSignature));

        // 5. SemanticInvalid (empty payload or mismatched payload bytes)
        let empty_payload = sign_envelope(&key, "alice", "allowed", &[], event_id, 1_000);
        prop_assert_eq!(gate.admit(path, &empty_payload, 1_000), Err(RejectReason::SemanticInvalid));
        let mut altered_payload = sign_envelope(&key, "alice", "allowed", &payload, event_id, 1_000);
        altered_payload.payload[0] ^= 0xFF;
        prop_assert_eq!(gate.admit(path, &altered_payload, 1_000), Err(RejectReason::SemanticInvalid));

        // 6. NotAuthorized
        let unauth_scope = sign_envelope(&key, "alice", "forbidden", &payload, event_id, 1_000);
        prop_assert_eq!(
            gate.admit(path, &unauth_scope, 1_000),
            Err(RejectReason::NotAuthorized {
                scope: "forbidden".to_owned(),
            })
        );

        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
    }

    #[test]
    fn prop_freshness_window_saturation_and_stale_future_skew_boundaries(
        seed in any::<[u8; 32]>(),
        event_id in any::<EventId>(),
        issued_at in arb_time(),
        now in arb_time(),
        max_age in arb_time(),
        max_future_skew in arb_time(),
        path in arb_path(),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let expected_within = issued_at <= now.saturating_add(max_future_skew)
            && now <= issued_at.saturating_add(max_age);
        prop_assert_eq!(window.is_within(issued_at, now), expected_within);

        let key = SigningKey::from_bytes(&seed);
        let mut gate = IngestGate::new(vec![make_auth(&key, "alice", &["s"])], window);
        let env = sign_envelope(&key, "alice", "s", b"ok", event_id, issued_at);
        let res = gate.admit(path, &env, now);

        if issued_at > now.saturating_add(max_future_skew) {
            let err = res.unwrap_err();
            prop_assert_eq!(&err, &RejectReason::FutureSkew);
            prop_assert!(err.is_freshness_error());
            prop_assert!(!err.is_replay());
        } else if now > issued_at.saturating_add(max_age) {
            let err = res.unwrap_err();
            prop_assert_eq!(&err, &RejectReason::Stale);
            prop_assert!(err.is_freshness_error());
            prop_assert!(!err.is_replay());
        } else {
            prop_assert!(res.is_ok());
        }
    }
}
