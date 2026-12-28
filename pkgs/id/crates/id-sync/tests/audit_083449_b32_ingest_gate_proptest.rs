#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::federation::slices::b32_ingest_gate`
//! (Run 76, seed `b91a8fe8606de3ea`).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    ED25519_PUBLIC_KEY_LEN, ED25519_SIGNATURE_LEN, FreshnessWindow, IngestGate, IngressPath,
    RejectReason, SignerAuthorization, payload_digest, sign_envelope,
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

fn arb_freshness() -> impl Strategy<Value = FreshnessWindow> {
    (0u64..=10_000u64, 0u64..=10_000u64).prop_map(|(max_age, max_future_skew)| FreshnessWindow {
        max_age,
        max_future_skew,
    })
}

proptest! {
    #[test]
    fn freshness_window_saturating_boundaries(
        max_age in any::<u64>(),
        max_future_skew in any::<u64>(),
        issued_at in any::<u64>(),
        now in any::<u64>(),
    ) {
        let w = FreshnessWindow { max_age, max_future_skew };
        let expected = issued_at <= now.saturating_add(max_future_skew)
            && now <= issued_at.saturating_add(max_age);
        prop_assert_eq!(w.is_within(issued_at, now), expected);
    }

    #[test]
    fn valid_envelope_admits_identically_across_all_ingress_paths_and_blocks_replay(
        seed in any::<[u8; 32]>(),
        signer in "[a-z0-9-]{1,16}",
        scope in "[a-z0-9/]{1,16}",
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        event_id in any::<[u8; 32]>(),
        freshness in arb_freshness(),
        now in 10_000u64..100_000u64,
        replay_path in arb_path(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let auth = SignerAuthorization {
            identity: signer.clone(),
            verifying_key: key.verifying_key().to_bytes(),
            scopes: BTreeSet::from([scope.clone()]),
        };
        let env = sign_envelope(&key, &signer, &scope, &payload, event_id, now);
        prop_assert_eq!(env.payload_digest, payload_digest(&payload));

        // Every ingress path applies identical admission rules.
        for path in IngressPath::ALL {
            let mut gate = IngestGate::new(vec![auth.clone()], freshness);
            prop_assert_eq!(gate.signer_count(), 1);
            prop_assert_eq!(gate.freshness(), freshness);
            prop_assert_eq!(gate.admitted_count(), 0);
            prop_assert!(!gate.is_admitted(&event_id));
            prop_assert_eq!(gate.admitted_digest(&event_id), None);

            let adm = gate.admit(path, &env, now).unwrap();
            prop_assert_eq!(adm.signer.as_str(), signer.as_str());
            prop_assert_eq!(adm.scope.as_str(), scope.as_str());
            prop_assert_eq!(adm.event_id, event_id);
            prop_assert_eq!(adm.path, path);
            prop_assert_eq!(gate.admitted_count(), 1);
            prop_assert!(gate.is_admitted(&event_id));
            prop_assert_eq!(gate.admitted_digest(&event_id), Some(&env.payload_digest));

            // Re-submitting on any path is rejected as Replay without mutating count.
            let replay_err = gate.admit(replay_path, &env, now).unwrap_err();
            prop_assert_eq!(&replay_err, &RejectReason::Replay);
            prop_assert!(replay_err.is_replay());
            prop_assert!(!replay_err.is_freshness_error());
            prop_assert_eq!(gate.admitted_count(), 1);
        }
    }

    #[test]
    fn gate_enforces_strict_check_precedence_and_never_mutates_on_rejection(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=32),
        event_id in any::<[u8; 32]>(),
        path in arb_path(),
        now in 5_000u64..50_000u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let auth = SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: key.verifying_key().to_bytes(),
            scopes: BTreeSet::from(["world/a".to_owned()]),
        };
        let freshness = FreshnessWindow {
            max_age: 100,
            max_future_skew: 10,
        };
        let mut gate = IngestGate::new(vec![auth], freshness);

        // 1. Unsigned takes precedence over everything else.
        let mut unsigned = sign_envelope(&other_key, "wrong", "", &[], event_id, 0);
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, now), Err(RejectReason::Unsigned));

        // 2. UnknownSigner when key is not in table.
        if other_key.verifying_key() != key.verifying_key() {
            let unknown = sign_envelope(&other_key, "alice", "world/a", &payload, event_id, now);
            prop_assert_eq!(gate.admit(path, &unknown, now), Err(RejectReason::UnknownSigner));
        }

        // 3. SignerMismatch when key is bound to "alice" but envelope claims "bob".
        let mismatch = sign_envelope(&key, "bob", "world/a", &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(path, &mismatch, now),
            Err(RejectReason::SignerMismatch {
                claimed: "bob".to_owned(),
                bound_to: "alice".to_owned(),
            })
        );

        // 4. InvalidSignature when signature bit is flipped.
        let mut bad_sig = sign_envelope(&key, "alice", "world/a", &payload, event_id, now);
        if let Some(ref mut sig) = bad_sig.signature {
            sig[0] ^= 1;
        }
        prop_assert_eq!(gate.admit(path, &bad_sig, now), Err(RejectReason::InvalidSignature));

        // 5. SemanticInvalid for empty payload or tampered payload bytes.
        let empty_payload = sign_envelope(&key, "alice", "world/a", &[], event_id, now);
        prop_assert_eq!(gate.admit(path, &empty_payload, now), Err(RejectReason::SemanticInvalid));

        let mut tampered_payload = sign_envelope(&key, "alice", "world/a", &payload, event_id, now);
        tampered_payload.payload[0] ^= 1;
        prop_assert_eq!(gate.admit(path, &tampered_payload, now), Err(RejectReason::SemanticInvalid));

        // 6. NotAuthorized when signer does not hold scope.
        let unauth = sign_envelope(&key, "alice", "world/b", &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(path, &unauth, now),
            Err(RejectReason::NotAuthorized {
                scope: "world/b".to_owned(),
            })
        );

        // 7. FutureSkew and Stale freshness errors.
        let future = sign_envelope(&key, "alice", "world/a", &payload, event_id, now + 11);
        let fut_err = gate.admit(path, &future, now).unwrap_err();
        prop_assert_eq!(&fut_err, &RejectReason::FutureSkew);
        prop_assert!(fut_err.is_freshness_error());

        let stale = sign_envelope(&key, "alice", "world/a", &payload, event_id, now - 101);
        let stale_err = gate.admit(path, &stale, now).unwrap_err();
        prop_assert_eq!(&stale_err, &RejectReason::Stale);
        prop_assert!(stale_err.is_freshness_error());

        // Gate remained completely unmodified across all rejections.
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
    }

    #[test]
    fn empty_signer_table_fails_closed_on_every_path(
        seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=16),
        event_id in any::<[u8; 32]>(),
        path in arb_path(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let env = sign_envelope(&key, "alice", "scope", &payload, event_id, 100);
        let mut gate = IngestGate::new(
            Vec::new(),
            FreshnessWindow {
                max_age: 100,
                max_future_skew: 100,
            },
        );
        prop_assert_eq!(gate.admit(path, &env, 100), Err(RejectReason::UnknownSigner));
        prop_assert_eq!(gate.admitted_count(), 0);
    }
}

#[test]
fn b32_constants_and_path_labels_are_stable() {
    assert_eq!(ED25519_PUBLIC_KEY_LEN, 32);
    assert_eq!(ED25519_SIGNATURE_LEN, 64);
    let labels: Vec<&str> = IngressPath::ALL.iter().map(|p| p.as_str()).collect();
    assert_eq!(
        labels,
        vec!["local", "loopback", "internal", "hosted", "remote"]
    );
}
