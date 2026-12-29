//! Property-based audit tests for `id_sync::federation::slices::b32_ingest_gate`.
//!
//! Covers saturating `FreshnessWindow` bounds, ingress-path invariance across
//! all five `IngressPath` variants, replay detection, fail-closed rejection
//! precedence (unsigned, unknown signer, signer mismatch, invalid signature,
//! semantic invalid, unauthorized scope, stale/future skew), and all-or-nothing
//! state preservation on every refusal.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    ED25519_SIGNATURE_LEN, FreshnessWindow, IngestGate, IngressPath, RejectReason,
    SignerAuthorization, payload_digest, sign_envelope,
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
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn freshness_window_is_within_matches_saturating_bounds_without_overflow(
        issued_at in any::<u64>(),
        now in any::<u64>(),
        max_age in any::<u64>(),
        max_future_skew in any::<u64>(),
    ) {
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let expected = issued_at <= now.saturating_add(max_future_skew)
            && now <= issued_at.saturating_add(max_age);
        prop_assert_eq!(win.is_within(issued_at, now), expected);
    }

    #[test]
    fn valid_envelope_admits_identically_on_any_path_and_rejects_replay(
        key_seed in prop::array::uniform32(any::<u8>()),
        event_id in prop::array::uniform32(any::<u8>()),
        signer in "[a-z0-9_-]{1,16}",
        scope in "[a-z0-9:/_-]{1,20}",
        payload in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in 1_000u64..100_000u64,
        age_offset in 0u64..=60u64,
        first_path in arb_path(),
        replay_path in arb_path(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let win = FreshnessWindow {
            max_age: 60,
            max_future_skew: 5,
        };
        let mut gate = IngestGate::new(vec![make_auth(&key, &signer, &[&scope])], win);
        let env = sign_envelope(&key, &signer, &scope, &payload, event_id, issued_at);
        let now = issued_at + age_offset;

        let admission = gate.admit(first_path, &env, now).unwrap();
        prop_assert_eq!(admission.signer, signer);
        prop_assert_eq!(admission.scope, scope);
        prop_assert_eq!(admission.event_id, event_id);
        prop_assert_eq!(admission.path, first_path);
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&payload_digest(&payload)));

        let replay = gate.admit(replay_path, &env, now).unwrap_err();
        prop_assert_eq!(&replay, &RejectReason::Replay);
        prop_assert!(replay.is_replay());
        prop_assert!(!replay.is_freshness_error());
        prop_assert_eq!(gate.admitted_count(), 1);
    }

    #[test]
    fn unsigned_unknown_mismatch_and_tampered_sig_fail_closed_with_zero_admissions(
        key_seed in prop::array::uniform32(any::<u8>()),
        event_id in prop::array::uniform32(any::<u8>()),
        payload in prop::collection::vec(any::<u8>(), 1..48),
        path in arb_path(),
        flip_idx in 0usize..ED25519_SIGNATURE_LEN,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let win = FreshnessWindow {
            max_age: 60,
            max_future_skew: 5,
        };
        let env = sign_envelope(&key, "alice", "scope:alpha", &payload, event_id, 1_000);

        // 1. Unsigned
        let mut gate = IngestGate::new(vec![make_auth(&key, "alice", &["scope:alpha"])], win);
        let mut unsigned = env.clone();
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, 1_000).unwrap_err(), RejectReason::Unsigned);
        prop_assert_eq!(gate.admitted_count(), 0);

        // 2. Unknown signer (empty table fails closed)
        let mut empty_gate = IngestGate::new(Vec::new(), win);
        prop_assert_eq!(
            empty_gate.admit(path, &env, 1_000).unwrap_err(),
            RejectReason::UnknownSigner
        );
        prop_assert_eq!(empty_gate.admitted_count(), 0);

        // 3. Signer mismatch
        let mut wrong_id = sign_envelope(&key, "mallory", "scope:alpha", &payload, event_id, 1_000);
        prop_assert_eq!(
            gate.admit(path, &wrong_id, 1_000).unwrap_err(),
            RejectReason::SignerMismatch {
                claimed: "mallory".to_owned(),
                bound_to: "alice".to_owned(),
            }
        );
        prop_assert_eq!(gate.admitted_count(), 0);

        // 4. Tampered signature
        wrong_id.signer = "alice".to_owned();
        let mut tampered = env;
        if let Some(ref mut sig) = tampered.signature {
            sig[flip_idx] ^= 0xFF;
        }
        prop_assert_eq!(
            gate.admit(path, &tampered, 1_000).unwrap_err(),
            RejectReason::InvalidSignature
        );
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
    }

    #[test]
    fn semantic_authorization_and_freshness_rejections_preserve_state(
        key_seed in prop::array::uniform32(any::<u8>()),
        event_id in prop::array::uniform32(any::<u8>()),
        payload in prop::collection::vec(any::<u8>(), 1..48),
        path in arb_path(),
        extra_skew in 1u64..1_000u64,
        extra_age in 1u64..1_000u64,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let win = FreshnessWindow {
            max_age: 60,
            max_future_skew: 5,
        };
        let mut gate = IngestGate::new(vec![make_auth(&key, "alice", &["scope:ok"])], win);

        // Empty payload -> SemanticInvalid
        let empty_payload = sign_envelope(&key, "alice", "scope:ok", &[], event_id, 1_000);
        prop_assert_eq!(
            gate.admit(path, &empty_payload, 1_000).unwrap_err(),
            RejectReason::SemanticInvalid
        );

        // Corrupted payload bytes (digest mismatch) -> SemanticInvalid
        let mut bad_payload = sign_envelope(&key, "alice", "scope:ok", &payload, event_id, 1_000);
        bad_payload.payload[0] ^= 0xFF;
        prop_assert_eq!(
            gate.admit(path, &bad_payload, 1_000).unwrap_err(),
            RejectReason::SemanticInvalid
        );

        // Unauthorized scope -> NotAuthorized
        let bad_scope = sign_envelope(&key, "alice", "scope:denied", &payload, event_id, 1_000);
        prop_assert_eq!(
            gate.admit(path, &bad_scope, 1_000).unwrap_err(),
            RejectReason::NotAuthorized {
                scope: "scope:denied".to_owned(),
            }
        );

        // FutureSkew
        let valid = sign_envelope(&key, "alice", "scope:ok", &payload, event_id, 1_000);
        let future_now = 1_000u64.saturating_sub(win.max_future_skew + extra_skew);
        if valid.issued_at > future_now.saturating_add(win.max_future_skew) {
            let err = gate.admit(path, &valid, future_now).unwrap_err();
            prop_assert_eq!(&err, &RejectReason::FutureSkew);
            prop_assert!(err.is_freshness_error());
        }

        // Stale
        let stale_now = 1_000 + win.max_age + extra_age;
        let stale_err = gate.admit(path, &valid, stale_now).unwrap_err();
        prop_assert_eq!(&stale_err, &RejectReason::Stale);
        prop_assert!(stale_err.is_freshness_error());
        prop_assert_eq!(gate.admitted_count(), 0);
    }
}
