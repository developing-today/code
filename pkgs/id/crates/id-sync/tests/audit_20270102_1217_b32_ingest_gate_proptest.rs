//! Property-based audit tests for [`id_sync::federation::slices::b32_ingest_gate`].
//!
//! Covers [`IngestGate::admit`] path-parity across all 5 [`IngressPath::ALL`]
//! variants, exact 6-step rejection precedence (`Unsigned`, `UnknownSigner`,
//! `SignerMismatch`, `InvalidSignature`, `SemanticInvalid`, `NotAuthorized`,
//! `FutureSkew`, `Stale`, `Replay`), [`FreshnessWindow::is_within`] saturating
//! boundary arithmetic, and state preservation on rejected envelopes.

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

fn arb_label(prefix: &'static str) -> impl Strategy<Value = String> {
    (0u16..=512).prop_map(move |n| format!("{prefix}-{n}"))
}

fn arb_payload() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..=128)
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

fn make_auth(key: &SigningKey, identity: &str, scope: &str) -> SignerAuthorization {
    let mut scopes = BTreeSet::new();
    scopes.insert(scope.to_owned());
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        scopes,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `FreshnessWindow::is_within` matches saturating `[now - max_age, now + max_future_skew]`
    /// without overflowing at `u64::MIN` or `u64::MAX`.
    #[test]
    fn freshness_window_saturating_bounds(
        issued_at in any::<u64>(),
        now in any::<u64>(),
        max_age in any::<u64>(),
        max_future_skew in any::<u64>(),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let expected = issued_at <= now.saturating_add(max_future_skew)
            && now <= issued_at.saturating_add(max_age);
        prop_assert_eq!(window.is_within(issued_at, now), expected);
    }

    /// Valid signed envelopes admit identically across every `IngressPath::ALL`
    /// variant, record the exact `payload_digest`, and reject any second
    /// presentation of the same `event_id` (even via a different path) as `Replay`.
    #[test]
    fn admit_path_parity_and_cross_path_replay_rejection(
        seed in arb_bytes32(),
        event_id in arb_bytes32(),
        signer in arb_label("node"),
        scope in arb_label("scope"),
        payload in arb_payload(),
        issued_at in 10_000u64..=1_000_000,
        max_age in 0u64..=5_000,
        max_future_skew in 0u64..=5_000,
        first_path in arb_path(),
        replay_path in arb_path(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut gate = IngestGate::new(vec![make_auth(&key, &signer, &scope)], window);
        prop_assert_eq!(gate.signer_count(), 1);
        prop_assert_eq!(gate.freshness(), window);
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));

        let env = sign_envelope(&key, &signer, &scope, &payload, event_id, issued_at);
        let admitted = gate
            .admit(first_path, &env, issued_at)
            .map_err(|err| TestCaseError::fail(format!("admit failed: {err}")))?;
        prop_assert_eq!(
            admitted,
            Admission {
                signer: signer.clone(),
                scope: scope.clone(),
                event_id,
                path: first_path,
            }
        );
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&payload_digest(&payload)));

        let replay = gate.admit(replay_path, &env, issued_at);
        prop_assert_eq!(replay, Err(RejectReason::Replay));
        prop_assert!(RejectReason::Replay.is_replay());
        prop_assert!(!RejectReason::Replay.is_freshness_error());
        prop_assert_eq!(gate.admitted_count(), 1);
    }

    /// Every gate check fails closed in strict order without mutating `admitted_count`,
    /// regardless of ingress path (including `IngressPath::Local`).
    #[test]
    fn admit_rejection_precedence_and_state_isolation(
        alice_seed in arb_bytes32(),
        stranger_seed in arb_bytes32(),
        event_id in arb_bytes32(),
        payload in arb_payload(),
        issued_at in 50_000u64..=1_000_000,
        path in arb_path(),
    ) {
        prop_assume!(alice_seed != stranger_seed);
        let alice_key = SigningKey::from_bytes(&alice_seed);
        let stranger_key = SigningKey::from_bytes(&stranger_seed);
        prop_assume!(
            alice_key.verifying_key().to_bytes() != stranger_key.verifying_key().to_bytes()
        );

        let window = FreshnessWindow {
            max_age: 100,
            max_future_skew: 50,
        };
        let mut gate = IngestGate::new(vec![make_auth(&alice_key, "alice", "allowed")], window);

        // 1. Unsigned
        let mut unsigned = sign_envelope(&alice_key, "alice", "allowed", &payload, event_id, issued_at);
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, issued_at), Err(RejectReason::Unsigned));

        // 2. UnknownSigner
        let unknown = sign_envelope(&stranger_key, "stranger", "allowed", &payload, event_id, issued_at);
        prop_assert_eq!(gate.admit(path, &unknown, issued_at), Err(RejectReason::UnknownSigner));

        // 3. SignerMismatch
        let mismatch = sign_envelope(&alice_key, "impostor", "allowed", &payload, event_id, issued_at);
        prop_assert_eq!(
            gate.admit(path, &mismatch, issued_at),
            Err(RejectReason::SignerMismatch {
                claimed: "impostor".to_owned(),
                bound_to: "alice".to_owned(),
            })
        );

        // 4. InvalidSignature
        let mut bad_sig = sign_envelope(&alice_key, "alice", "allowed", &payload, event_id, issued_at);
        if let Some(sig) = bad_sig.signature.as_mut() {
            sig[0] ^= 0x01;
        }
        prop_assert_eq!(gate.admit(path, &bad_sig, issued_at), Err(RejectReason::InvalidSignature));

        // 5. SemanticInvalid (empty payload / tampered payload bytes with valid preimage signature)
        let empty_payload = sign_envelope(&alice_key, "alice", "allowed", &[], event_id, issued_at);
        prop_assert_eq!(
            gate.admit(path, &empty_payload, issued_at),
            Err(RejectReason::SemanticInvalid)
        );
        let mut tampered_body =
            sign_envelope(&alice_key, "alice", "allowed", &payload, event_id, issued_at);
        tampered_body.payload[0] ^= 0xFF;
        prop_assert_eq!(
            gate.admit(path, &tampered_body, issued_at),
            Err(RejectReason::SemanticInvalid)
        );

        // 6. NotAuthorized
        let wrong_scope = sign_envelope(&alice_key, "alice", "forbidden", &payload, event_id, issued_at);
        prop_assert_eq!(
            gate.admit(path, &wrong_scope, issued_at),
            Err(RejectReason::NotAuthorized {
                scope: "forbidden".to_owned(),
            })
        );

        // 7. FutureSkew and Stale exact boundaries
        let valid = sign_envelope(&alice_key, "alice", "allowed", &payload, event_id, issued_at);
        let future_err = gate.admit(path, &valid, issued_at - window.max_future_skew - 1);
        prop_assert_eq!(future_err, Err(RejectReason::FutureSkew));
        prop_assert!(RejectReason::FutureSkew.is_freshness_error());

        let stale_err = gate.admit(path, &valid, issued_at + window.max_age + 1);
        prop_assert_eq!(stale_err, Err(RejectReason::Stale));
        prop_assert!(RejectReason::Stale.is_freshness_error());

        // Zero state mutations across all rejections.
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
    }
}
