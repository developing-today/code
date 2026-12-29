//! Property-based tests for `id_sync::federation::slices::b32_ingest_gate`
//! (Crate Audit 1A, 2026-12-28 09:18 UTC; Refs #4406, Refs #25105).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    Admission, FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization,
    payload_digest, sign_envelope,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

fn arb_nonempty_bytes() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..64)
}

proptest! {
    #[test]
    fn all_ingress_paths_enforce_identical_admission_and_cross_path_replay(
        signer_seed in arb_bytes32(),
        event_id in arb_bytes32(),
        payload in arb_nonempty_bytes(),
        first_path in arb_path(),
        second_path in arb_path(),
        issued_at in 1_000u64..100_000,
        max_age in 10u64..1_000,
        max_future_skew in 0u64..100,
    ) {
        let sk = SigningKey::from_bytes(&signer_seed);
        let vk = sk.verifying_key().to_bytes();
        let scope = "world:alpha".to_owned();
        let mut scopes = BTreeSet::new();
        scopes.insert(scope.clone());

        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "alice".to_owned(),
                verifying_key: vk,
                scopes,
            }],
            win,
        );
        prop_assert_eq!(gate.signer_count(), 1);
        prop_assert_eq!(gate.freshness(), win);

        let env = sign_envelope(&sk, "alice", &scope, &payload, event_id, issued_at);
        let admitted = gate.admit(first_path, &env, issued_at);
        prop_assert_eq!(
            admitted,
            Ok(Admission {
                signer: "alice".to_owned(),
                scope,
                event_id,
                path: first_path,
            })
        );
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&payload_digest(&payload)));

        // Replaying the same event_id over any ingress path (including Local) is rejected.
        let replay = gate.admit(second_path, &env, issued_at);
        prop_assert_eq!(replay.clone(), Err(RejectReason::Replay));
        if let Err(err) = replay {
            prop_assert!(err.is_replay());
            prop_assert!(!err.is_freshness_error());
        }
        prop_assert_eq!(gate.admitted_count(), 1);
    }

    #[test]
    fn rejection_precedence_and_zero_state_mutation(
        alice_seed in arb_bytes32(),
        unknown_seed in arb_bytes32(),
        event_id in arb_bytes32(),
        payload in arb_nonempty_bytes(),
        path in arb_path(),
        now in 10_000u64..100_000,
        max_age in 10u64..1_000,
        max_future_skew in 0u64..100,
    ) {
        prop_assume!(alice_seed != unknown_seed);

        let alice_sk = SigningKey::from_bytes(&alice_seed);
        let alice_vk = alice_sk.verifying_key().to_bytes();
        let unknown_sk = SigningKey::from_bytes(&unknown_seed);

        let mut scopes = BTreeSet::new();
        scopes.insert("scope:ok".to_owned());

        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "alice".to_owned(),
                verifying_key: alice_vk,
                scopes,
            }],
            FreshnessWindow {
                max_age,
                max_future_skew,
            },
        );

        let valid = sign_envelope(&alice_sk, "alice", "scope:ok", &payload, event_id, now);

        // 1. Unsigned
        let mut unsigned = valid.clone();
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, now), Err(RejectReason::Unsigned));

        // 2. UnknownSigner
        let unknown_env = sign_envelope(&unknown_sk, "bob", "scope:ok", &payload, event_id, now);
        prop_assert_eq!(gate.admit(path, &unknown_env, now), Err(RejectReason::UnknownSigner));

        // 3. SignerMismatch (checked before signature validity)
        let mut wrong_claim = valid.clone();
        wrong_claim.signer = "imposter".to_owned();
        prop_assert_eq!(
            gate.admit(path, &wrong_claim, now),
            Err(RejectReason::SignerMismatch {
                claimed: "imposter".to_owned(),
                bound_to: "alice".to_owned(),
            })
        );

        // 4. InvalidSignature
        let mut bad_sig = valid.clone();
        if let Some(ref mut sig) = bad_sig.signature {
            sig[0] ^= 0xff;
        }
        prop_assert_eq!(gate.admit(path, &bad_sig, now), Err(RejectReason::InvalidSignature));

        // 5. SemanticInvalid: empty payload, empty scope, or tampered payload bytes
        let empty_payload = sign_envelope(&alice_sk, "alice", "scope:ok", b"", event_id, now);
        prop_assert_eq!(gate.admit(path, &empty_payload, now), Err(RejectReason::SemanticInvalid));

        let empty_scope = sign_envelope(&alice_sk, "alice", "", &payload, event_id, now);
        prop_assert_eq!(gate.admit(path, &empty_scope, now), Err(RejectReason::SemanticInvalid));

        let mut tampered_body = valid.clone();
        tampered_body.payload[0] ^= 0xff;
        prop_assert_eq!(gate.admit(path, &tampered_body, now), Err(RejectReason::SemanticInvalid));

        // 6. NotAuthorized
        let unauth = sign_envelope(&alice_sk, "alice", "scope:forbidden", &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(path, &unauth, now),
            Err(RejectReason::NotAuthorized {
                scope: "scope:forbidden".to_owned(),
            })
        );

        // 7. FutureSkew and Stale
        let future_ts = now.saturating_add(max_future_skew).saturating_add(1);
        let future_env = sign_envelope(&alice_sk, "alice", "scope:ok", &payload, event_id, future_ts);
        let future_err = gate.admit(path, &future_env, now);
        prop_assert_eq!(future_err.clone(), Err(RejectReason::FutureSkew));
        if let Err(err) = future_err {
            prop_assert!(err.is_freshness_error());
        }

        let stale_ts = now.saturating_sub(max_age).saturating_sub(1);
        let stale_env = sign_envelope(&alice_sk, "alice", "scope:ok", &payload, event_id, stale_ts);
        let stale_err = gate.admit(path, &stale_env, now);
        prop_assert_eq!(stale_err.clone(), Err(RejectReason::Stale));
        if let Err(err) = stale_err {
            prop_assert!(err.is_freshness_error());
        }

        // All-or-nothing: none of the rejected envelopes mutated admitted state.
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
    }

    #[test]
    fn freshness_window_boundaries_use_saturating_arithmetic(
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
}
