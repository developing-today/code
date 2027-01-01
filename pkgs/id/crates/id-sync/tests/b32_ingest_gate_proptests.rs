//! Property-based tests for `id_sync::federation::slices::b32_ingest_gate`.
//!
//! Covers universal path parity across all 5 `IngressPath::ALL` variants,
//! ordered 6-stage fail-closed validation (signature presence, signer binding,
//! Ed25519 signature integrity, semantic digest/non-empty checks, scope
//! authorization, saturating freshness window, and event-id replay protection),
//! and atomic refusal invariants.
//!
//! Refs #10233.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    EventId, FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization,
    payload_digest, sign_envelope,
};
use proptest::prelude::*;

fn make_gate(
    sk: &SigningKey,
    identity: &str,
    scopes: &[&str],
    max_age: u64,
    max_future_skew: u64,
) -> IngestGate {
    let auth = SignerAuthorization {
        identity: String::from(identity),
        verifying_key: sk.verifying_key().to_bytes(),
        scopes: scopes
            .iter()
            .map(|s| String::from(*s))
            .collect::<BTreeSet<_>>(),
    };
    IngestGate::new(
        vec![auth],
        FreshnessWindow {
            max_age,
            max_future_skew,
        },
    )
}

proptest! {
    #[test]
    fn universal_gate_path_parity_and_replay_protection(
        seed in any::<[u8; 32]>(),
        event_id in any::<EventId>(),
        payload in prop::collection::vec(any::<u8>(), 1..=128),
        now in 100_u64..=10_000,
        max_age in 10_u64..=1_000,
        max_future_skew in 0_u64..=200,
        path_idx in 0_usize..5_usize,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let path = IngressPath::ALL[path_idx];
        let mut gate = make_gate(&sk, "peer-alpha", &["scope/a", "scope/b"], max_age, max_future_skew);
        prop_assert_eq!(gate.signer_count(), 1);
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
        prop_assert!(gate.admitted_digest(&event_id).is_none());
        prop_assert_eq!(
            gate.freshness(),
            FreshnessWindow {
                max_age,
                max_future_skew,
            }
        );

        let env = sign_envelope(&sk, "peer-alpha", "scope/a", &payload, event_id, now);
        prop_assert_eq!(env.payload_digest, payload_digest(&payload));

        let Ok(adm) = gate.admit(path, &env, now) else {
            return Err(TestCaseError::fail("valid signed envelope was refused"));
        };
        prop_assert_eq!(adm.signer, "peer-alpha");
        prop_assert_eq!(adm.scope, "scope/a");
        prop_assert_eq!(adm.event_id, event_id);
        prop_assert_eq!(adm.path, path);
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&env.payload_digest));

        // Re-submitting the same event_id on ANY ingress path is rejected as Replay.
        for replay_path in IngressPath::ALL {
            let err = gate.admit(replay_path, &env, now);
            prop_assert_eq!(&err, &Err(RejectReason::Replay));
            if let Err(reason) = err {
                prop_assert!(reason.is_replay());
                prop_assert!(!reason.is_freshness_error());
            }
        }
        prop_assert_eq!(gate.admitted_count(), 1);
    }

    #[test]
    fn ordered_rejection_stages_and_atomic_refusal_across_all_paths(
        seed_good in any::<[u8; 32]>(),
        seed_unknown in any::<[u8; 32]>(),
        event_id in any::<EventId>(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        now in 200_u64..=5_000,
        max_age in 20_u64..=500,
        max_future_skew in 5_u64..=100,
    ) {
        prop_assume!(seed_good != seed_unknown);
        let sk_good = SigningKey::from_bytes(&seed_good);
        let sk_unknown = SigningKey::from_bytes(&seed_unknown);
        let mut gate = make_gate(&sk_good, "peer-good", &["scope/ok"], max_age, max_future_skew);

        // Stage 1: Unsigned (fails even on IngressPath::Local).
        let mut unsigned = sign_envelope(&sk_good, "peer-good", "scope/ok", &payload, event_id, now);
        unsigned.signature = None;
        for path in IngressPath::ALL {
            prop_assert_eq!(gate.admit(path, &unsigned, now), Err(RejectReason::Unsigned));
        }

        // Stage 2a: UnknownSigner.
        let env_unk = sign_envelope(&sk_unknown, "peer-good", "scope/ok", &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(IngressPath::Local, &env_unk, now),
            Err(RejectReason::UnknownSigner)
        );

        // Stage 2b: SignerMismatch (valid key bound to peer-good, but envelope claims peer-impostor).
        let env_mismatch = sign_envelope(&sk_good, "peer-impostor", "scope/ok", &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(IngressPath::Internal, &env_mismatch, now),
            Err(RejectReason::SignerMismatch {
                claimed: String::from("peer-impostor"),
                bound_to: String::from("peer-good"),
            })
        );

        // Stage 3: InvalidSignature (flipped signature byte).
        let mut env_bad_sig = sign_envelope(&sk_good, "peer-good", "scope/ok", &payload, event_id, now);
        if let Some(sig) = env_bad_sig.signature.as_mut() {
            sig[0] ^= 0xFF;
        }
        prop_assert_eq!(
            gate.admit(IngressPath::Remote, &env_bad_sig, now),
            Err(RejectReason::InvalidSignature)
        );

        // Stage 4: SemanticInvalid (empty payload, empty scope, or tampered payload bytes).
        let env_empty_payload = sign_envelope(&sk_good, "peer-good", "scope/ok", &[], event_id, now);
        prop_assert_eq!(
            gate.admit(IngressPath::Loopback, &env_empty_payload, now),
            Err(RejectReason::SemanticInvalid)
        );
        let env_empty_scope = sign_envelope(&sk_good, "peer-good", "", &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(IngressPath::Hosted, &env_empty_scope, now),
            Err(RejectReason::SemanticInvalid)
        );
        let mut env_tampered_bytes = sign_envelope(&sk_good, "peer-good", "scope/ok", &payload, event_id, now);
        env_tampered_bytes.payload[0] ^= 0x01;
        prop_assert_eq!(
            gate.admit(IngressPath::Local, &env_tampered_bytes, now),
            Err(RejectReason::SemanticInvalid)
        );

        // Stage 5: NotAuthorized (unauthorized scope).
        let env_unauth = sign_envelope(&sk_good, "peer-good", "scope/forbidden", &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(IngressPath::Local, &env_unauth, now),
            Err(RejectReason::NotAuthorized {
                scope: String::from("scope/forbidden"),
            })
        );

        // Stage 6: FreshnessWindow boundaries (Stale and FutureSkew).
        let win = gate.freshness();
        let future_ts = now.saturating_add(max_future_skew).saturating_add(1);
        prop_assert!(!win.is_within(future_ts, now));
        let env_future = sign_envelope(&sk_good, "peer-good", "scope/ok", &payload, event_id, future_ts);
        let future_err = gate.admit(IngressPath::Remote, &env_future, now);
        prop_assert_eq!(&future_err, &Err(RejectReason::FutureSkew));
        if let Err(reason) = future_err {
            prop_assert!(reason.is_freshness_error());
            prop_assert!(!reason.is_replay());
        }

        let stale_ts = now.saturating_sub(max_age).saturating_sub(1);
        if now > stale_ts.saturating_add(max_age) {
            prop_assert!(!win.is_within(stale_ts, now));
            let env_stale = sign_envelope(&sk_good, "peer-good", "scope/ok", &payload, event_id, stale_ts);
            let stale_err = gate.admit(IngressPath::Remote, &env_stale, now);
            prop_assert_eq!(&stale_err, &Err(RejectReason::Stale));
            if let Err(reason) = stale_err {
                prop_assert!(reason.is_freshness_error());
            }
        }

        // All refusals leave gate state completely unchanged.
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));

        // Exact inclusive freshness boundaries succeed (saturating at u64::MAX).
        let boundary_win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        prop_assert!(boundary_win.is_within(now, now));
        prop_assert!(boundary_win.is_within(now.saturating_add(max_future_skew), now));
        prop_assert!(boundary_win.is_within(now, now.saturating_add(max_age)));
        prop_assert!(boundary_win.is_within(u64::MAX, u64::MAX));
    }

    #[test]
    fn empty_signer_table_always_fails_closed(
        seed in any::<[u8; 32]>(),
        event_id in any::<EventId>(),
        payload in prop::collection::vec(any::<u8>(), 1..=32),
        now in 10_u64..=1_000,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let mut gate = IngestGate::new(
            Vec::new(),
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 10,
            },
        );
        prop_assert_eq!(gate.signer_count(), 0);
        let env = sign_envelope(&sk, "local-node", "scope/local", &payload, event_id, now);
        for path in IngressPath::ALL {
            prop_assert!(!path.as_str().is_empty());
            prop_assert_eq!(gate.admit(path, &env, now), Err(RejectReason::UnknownSigner));
        }
        prop_assert_eq!(gate.admitted_count(), 0);
    }
}
