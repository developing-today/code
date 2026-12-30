//! Property-based tests for [`id_sync::federation::slices::b32_ingest_gate`].
//!
//! Covers all 5 [`IngressPath`] variants for identical gate enforcement,
//! strict 6-stage [`RejectReason`] precedence, [`FreshnessWindow::is_within`]
//! saturating bounds, fail-closed refusal state invariance, and
//! [`RejectReason::Replay`] enforcement.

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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn gate_enforces_identical_six_stage_rules_across_every_ingress_path(
        signer_seed in any::<[u8; 32]>(),
        unknown_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        issued_at in 500_u64..=10_000_u64,
        max_age in 10_u64..=200_u64,
        max_future_skew in 0_u64..=50_u64,
        path in arb_path(),
    ) {
        prop_assume!(signer_seed != unknown_seed);

        let signer_key = SigningKey::from_bytes(&signer_seed);
        let unknown_key = SigningKey::from_bytes(&unknown_seed);
        let signer_vk = signer_key.verifying_key().to_bytes();

        let mut scopes = BTreeSet::new();
        scopes.insert("scope-ok".to_owned());
        let auth = SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: signer_vk,
            scopes,
        };
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut gate = IngestGate::new(vec![auth], win);
        prop_assert_eq!(gate.signer_count(), 1);
        prop_assert_eq!(gate.freshness(), win);

        let valid = sign_envelope(&signer_key, "alice", "scope-ok", &payload, event_id, issued_at);

        // Stage 1: Unsigned rejected before binding or signature checks.
        let mut unsigned = valid.clone();
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, issued_at), Err(RejectReason::Unsigned));

        // Stage 2a: UnknownSigner rejected.
        let from_unknown = sign_envelope(&unknown_key, "mallory", "scope-ok", &payload, event_id, issued_at);
        prop_assert_eq!(gate.admit(path, &from_unknown, issued_at), Err(RejectReason::UnknownSigner));

        // Stage 2b: SignerMismatch (valid key bound to "alice", envelope claims "bob").
        let wrong_identity = sign_envelope(&signer_key, "bob", "scope-ok", &payload, event_id, issued_at);
        prop_assert_eq!(
            gate.admit(path, &wrong_identity, issued_at),
            Err(RejectReason::SignerMismatch {
                claimed: "bob".to_owned(),
                bound_to: "alice".to_owned(),
            })
        );

        // Stage 3: InvalidSignature.
        let mut bad_sig = valid.clone();
        if let Some(ref mut sig) = bad_sig.signature {
            sig[0] ^= 0x01;
        }
        prop_assert_eq!(gate.admit(path, &bad_sig, issued_at), Err(RejectReason::InvalidSignature));

        // Stage 4: SemanticInvalid (empty payload or tampered payload bytes).
        let empty_payload = sign_envelope(&signer_key, "alice", "scope-ok", &[], event_id, issued_at);
        prop_assert_eq!(gate.admit(path, &empty_payload, issued_at), Err(RejectReason::SemanticInvalid));

        let mut mutated_body = valid.clone();
        mutated_body.payload[0] ^= 0xFF;
        prop_assert_eq!(gate.admit(path, &mutated_body, issued_at), Err(RejectReason::SemanticInvalid));

        // Stage 5: NotAuthorized for an unconfigured scope.
        let wrong_scope = sign_envelope(&signer_key, "alice", "scope-denied", &payload, event_id, issued_at);
        prop_assert_eq!(
            gate.admit(path, &wrong_scope, issued_at),
            Err(RejectReason::NotAuthorized {
                scope: "scope-denied".to_owned(),
            })
        );

        // Stage 6a: FutureSkew and Stale freshness checks.
        let too_early_now = issued_at.saturating_sub(max_future_skew).saturating_sub(1);
        let future_err = gate.admit(path, &valid, too_early_now);
        prop_assert_eq!(&future_err, &Err(RejectReason::FutureSkew));
        if let Err(err) = future_err {
            prop_assert!(err.is_freshness_error());
            prop_assert!(!err.is_replay());
        }

        let too_late_now = issued_at.saturating_add(max_age).saturating_add(1);
        let stale_err = gate.admit(path, &valid, too_late_now);
        prop_assert_eq!(&stale_err, &Err(RejectReason::Stale));
        if let Err(err) = stale_err {
            prop_assert!(err.is_freshness_error());
        }

        // All refusals leave gate state untouched.
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), None);

        // Valid admission succeeds and records exact path and digest.
        let admission = gate
            .admit(path, &valid, issued_at)
            .map_err(|e| TestCaseError::fail(format!("valid admit failed: {e}")))?;
        prop_assert_eq!(admission.signer, "alice");
        prop_assert_eq!(admission.scope, "scope-ok");
        prop_assert_eq!(admission.event_id, event_id);
        prop_assert_eq!(admission.path, path);
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&payload_digest(&payload)));

        // Stage 6b: Replaying the same event_id on ANY ingress path is refused as Replay.
        for replay_path in IngressPath::ALL {
            let replay_err = gate.admit(replay_path, &valid, issued_at);
            prop_assert_eq!(&replay_err, &Err(RejectReason::Replay));
            if let Err(err) = replay_err {
                prop_assert!(err.is_replay());
                prop_assert!(!err.is_freshness_error());
            }
        }
        prop_assert_eq!(gate.admitted_count(), 1);
    }

    #[test]
    fn freshness_window_saturates_without_overflow_near_u64_bounds(
        issued_at in prop_oneof![0_u64..=100_u64, (u64::MAX - 100)..=u64::MAX],
        now in prop_oneof![0_u64..=100_u64, (u64::MAX - 100)..=u64::MAX],
        max_age in 0_u64..=500_u64,
        max_future_skew in 0_u64..=500_u64,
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
