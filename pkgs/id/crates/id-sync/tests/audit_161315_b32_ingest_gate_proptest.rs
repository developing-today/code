//! Property-based audit suite for `id_sync::federation::slices::b32_ingest_gate` (#10233).
//!
//! Covers:
//! - Saturating `FreshnessWindow::is_within` arithmetic across `0..=u64::MAX`.
//! - Ingress-path invariance and replay rejection across all five `IngressPath` variants.
//! - Fail-closed rejection precedence (unsigned, unknown signer, signer mismatch,
//!   invalid signature, semantic invalid, unauthorized scope, future skew, stale)
//!   with zero state mutation on refusal.
//!
//! Refs #10233.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, payload_digest,
    sign_envelope,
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
        scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn freshness_window_saturates_without_overflow(
        issued_at in any::<u64>(),
        now in any::<u64>(),
        max_age in any::<u64>(),
        max_future_skew in any::<u64>(),
    ) {
        let win = FreshnessWindow { max_age, max_future_skew };
        let expected = issued_at <= now.saturating_add(max_future_skew)
            && now <= issued_at.saturating_add(max_age);
        prop_assert_eq!(win.is_within(issued_at, now), expected);
    }

    #[test]
    fn admission_records_path_and_blocks_replay_on_every_ingress_path(
        key_bytes in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in 100u64..100_000u64,
        age in 0u64..300u64,
        first_path in arb_path(),
    ) {
        let sk = SigningKey::from_bytes(&key_bytes);
        let auth = make_auth(&sk, "peer-a", &["scope.sync"]);
        let win = FreshnessWindow { max_age: 300, max_future_skew: 30 };
        let mut gate = IngestGate::new(vec![auth], win);
        prop_assert_eq!(gate.signer_count(), 1);
        prop_assert_eq!(gate.freshness(), win);

        let env = sign_envelope(&sk, "peer-a", "scope.sync", &payload, event_id, issued_at);
        let now = issued_at + age;
        let adm = gate.admit(first_path, &env, now).unwrap();

        prop_assert_eq!(adm.signer, "peer-a");
        prop_assert_eq!(adm.scope, "scope.sync");
        prop_assert_eq!(adm.event_id, event_id);
        prop_assert_eq!(adm.path, first_path);
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&payload_digest(&payload)));

        // Replaying the same envelope on any of the 5 ingress paths must fail with Replay.
        let mut labels = BTreeSet::new();
        for replay_path in IngressPath::ALL {
            labels.insert(replay_path.as_str());
            let err = gate.admit(replay_path, &env, now).unwrap_err();
            prop_assert_eq!(&err, &RejectReason::Replay);
            prop_assert!(err.is_replay());
            prop_assert!(!err.is_freshness_error());
        }
        prop_assert_eq!(labels.len(), 5);
        prop_assert_eq!(gate.admitted_count(), 1);
    }

    #[test]
    fn fail_closed_checks_preserve_empty_state_across_paths(
        key_bytes in any::<[u8; 32]>(),
        other_key_bytes in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..32),
        path in arb_path(),
        bit_pos in 0usize..64usize,
    ) {
        prop_assume!(key_bytes != other_key_bytes);
        let sk = SigningKey::from_bytes(&key_bytes);
        let other_sk = SigningKey::from_bytes(&other_key_bytes);
        let auth = make_auth(&sk, "peer-a", &["scope.allowed"]);
        let win = FreshnessWindow { max_age: 60, max_future_skew: 10 };
        let mut gate = IngestGate::new(vec![auth], win);
        let now = 1_000u64;

        // 1. Unsigned
        let mut unsigned = sign_envelope(&sk, "peer-a", "scope.allowed", &payload, event_id, now);
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, now), Err(RejectReason::Unsigned));

        // 2. UnknownSigner
        let unknown = sign_envelope(&other_sk, "peer-a", "scope.allowed", &payload, event_id, now);
        prop_assert_eq!(gate.admit(path, &unknown, now), Err(RejectReason::UnknownSigner));

        // 3. SignerMismatch
        let mismatch = sign_envelope(&sk, "peer-impostor", "scope.allowed", &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(path, &mismatch, now),
            Err(RejectReason::SignerMismatch {
                claimed: "peer-impostor".to_owned(),
                bound_to: "peer-a".to_owned(),
            })
        );

        // 4. InvalidSignature
        let mut bad_sig = sign_envelope(&sk, "peer-a", "scope.allowed", &payload, event_id, now);
        if let Some(ref mut sig) = bad_sig.signature {
            sig[bit_pos] ^= 0x01;
        }
        prop_assert_eq!(gate.admit(path, &bad_sig, now), Err(RejectReason::InvalidSignature));

        // 5. SemanticInvalid (empty payload)
        let empty_payload = sign_envelope(&sk, "peer-a", "scope.allowed", &[], event_id, now);
        prop_assert_eq!(gate.admit(path, &empty_payload, now), Err(RejectReason::SemanticInvalid));

        // 6. NotAuthorized
        let unauth = sign_envelope(&sk, "peer-a", "scope.denied", &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(path, &unauth, now),
            Err(RejectReason::NotAuthorized {
                scope: "scope.denied".to_owned(),
            })
        );

        // 7. FutureSkew & Stale
        let future_env = sign_envelope(&sk, "peer-a", "scope.allowed", &payload, event_id, now + 11);
        let future_err = gate.admit(path, &future_env, now).unwrap_err();
        prop_assert_eq!(&future_err, &RejectReason::FutureSkew);
        prop_assert!(future_err.is_freshness_error());

        let stale_env = sign_envelope(&sk, "peer-a", "scope.allowed", &payload, event_id, now - 61);
        let stale_err = gate.admit(path, &stale_env, now).unwrap_err();
        prop_assert_eq!(&stale_err, &RejectReason::Stale);
        prop_assert!(stale_err.is_freshness_error());

        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
    }
}
