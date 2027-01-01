//! Property-based audit tests for `id_sync::federation::slices::b32_ingest_gate`.
//!
//! Covers path-invariant admission across all `IngressPath` variants, ordered
//! 6-stage `RejectReason` precedence (`Unsigned` -> `UnknownSigner` ->
//! `SignerMismatch` -> `InvalidSignature` -> `SemanticInvalid` ->
//! `NotAuthorized` -> `FutureSkew` -> `Stale` -> `Replay`), `FreshnessWindow`
//! saturating boundary arithmetic, and state-preservation on every refusal.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, payload_digest,
    sign_envelope,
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

fn key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn make_auth(identity: &str, key: &SigningKey, scopes: &[&str]) -> SignerAuthorization {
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
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `FreshnessWindow::is_within` matches saturating `[now - max_age, now + max_future_skew]`
    /// without overflow even near `0` and `u64::MAX`.
    #[test]
    fn freshness_window_saturating_bounds(
        max_age in any::<u64>(),
        max_future_skew in any::<u64>(),
        issued_at in any::<u64>(),
        now in any::<u64>(),
    ) {
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let expected = issued_at <= now.saturating_add(max_future_skew)
            && now <= issued_at.saturating_add(max_age);
        prop_assert_eq!(win.is_within(issued_at, now), expected);
    }

    /// Valid signed envelopes are admitted identically across every `IngressPath`,
    /// recording the exact path, digest, and event ID, and any second submission
    /// on any path is rejected as `RejectReason::Replay`.
    #[test]
    fn valid_envelope_admits_on_any_ingress_path_and_rejects_replay(
        seed in arb_bytes32(),
        event_id in arb_bytes32(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        path1 in arb_path(),
        path2 in arb_path(),
        issued_at in 100u64..=100_000,
        max_age in 1u64..=1_000,
        max_skew in 0u64..=100,
        age_delta in 0u64..=1_000,
    ) {
        let sk = key_from_seed(seed);
        let auth = make_auth("node-alpha", &sk, &["world:alpha"]);
        let win = FreshnessWindow {
            max_age,
            max_future_skew: max_skew,
        };
        let mut gate = IngestGate::new(vec![auth], win);
        prop_assert_eq!(gate.signer_count(), 1);
        prop_assert_eq!(gate.freshness(), win);

        let env = sign_envelope(&sk, "node-alpha", "world:alpha", &payload, event_id, issued_at);
        let now = issued_at.saturating_add(age_delta % (max_age + 1));

        let adm = gate.admit(path1, &env, now).unwrap();
        prop_assert_eq!(adm.signer, "node-alpha");
        prop_assert_eq!(adm.scope, "world:alpha");
        prop_assert_eq!(adm.event_id, event_id);
        prop_assert_eq!(adm.path, path1);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&payload_digest(&payload)));

        // Re-submitting on any ingress path fails with Replay.
        let err = gate.admit(path2, &env, now).unwrap_err();
        // `RejectReason` is `Clone`, not `Copy`: check predicates before
        // `prop_assert_eq!` moves the value.
        prop_assert!(err.is_replay());
        prop_assert!(!err.is_freshness_error());
        prop_assert_eq!(err, RejectReason::Replay);
        prop_assert_eq!(gate.admitted_count(), 1);
    }

    /// Every gate rejection stage (`Unsigned`, `UnknownSigner`, `SignerMismatch`,
    /// `InvalidSignature`, `SemanticInvalid`, `NotAuthorized`, `FutureSkew`,
    /// `Stale`) fires identically regardless of `IngressPath` (including `Local`
    /// and `Loopback`) and never mutates `admitted_count()`.
    #[test]
    fn all_rejection_stages_are_path_invariant_and_preserve_gate_state(
        seed in arb_bytes32(),
        stranger_seed in arb_bytes32(),
        event_id in arb_bytes32(),
        payload in prop::collection::vec(any::<u8>(), 1..=32),
        path in arb_path(),
        issued_at in 500u64..=100_000,
        flip_byte in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let sk = key_from_seed(seed);
        let stranger_sk = key_from_seed(stranger_seed);
        prop_assume!(sk.verifying_key().to_bytes() != stranger_sk.verifying_key().to_bytes());

        let auth = make_auth("node-a", &sk, &["scope:ok"]);
        let win = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut gate = IngestGate::new(vec![auth], win);

        let valid = sign_envelope(&sk, "node-a", "scope:ok", &payload, event_id, issued_at);

        // 1. Unsigned.
        let mut unsigned = valid.clone();
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, issued_at), Err(RejectReason::Unsigned));

        // 2. UnknownSigner.
        let unknown = sign_envelope(&stranger_sk, "node-a", "scope:ok", &payload, event_id, issued_at);
        prop_assert_eq!(gate.admit(path, &unknown, issued_at), Err(RejectReason::UnknownSigner));

        // 3. SignerMismatch (bound key claiming wrong identity).
        let mismatch = sign_envelope(&sk, "node-imposter", "scope:ok", &payload, event_id, issued_at);
        prop_assert_eq!(
            gate.admit(path, &mismatch, issued_at),
            Err(RejectReason::SignerMismatch {
                claimed: "node-imposter".to_owned(),
                bound_to: "node-a".to_owned(),
            })
        );

        // 4. InvalidSignature.
        let mut bad_sig = valid.clone();
        let mut sig_bytes = bad_sig.signature.unwrap();
        sig_bytes[flip_byte] ^= flip_mask;
        bad_sig.signature = Some(sig_bytes);
        prop_assert_eq!(gate.admit(path, &bad_sig, issued_at), Err(RejectReason::InvalidSignature));

        // 5. SemanticInvalid: empty payload, empty scope, or tampered payload bytes.
        let empty_payload = sign_envelope(&sk, "node-a", "scope:ok", &[], event_id, issued_at);
        prop_assert_eq!(gate.admit(path, &empty_payload, issued_at), Err(RejectReason::SemanticInvalid));

        let empty_scope = sign_envelope(&sk, "node-a", "", &payload, event_id, issued_at);
        prop_assert_eq!(gate.admit(path, &empty_scope, issued_at), Err(RejectReason::SemanticInvalid));

        let mut tampered_payload = valid.clone();
        tampered_payload.payload[0] ^= 0xFF;
        prop_assert_eq!(gate.admit(path, &tampered_payload, issued_at), Err(RejectReason::SemanticInvalid));

        // 6. NotAuthorized.
        let wrong_scope = sign_envelope(&sk, "node-a", "scope:forbidden", &payload, event_id, issued_at);
        prop_assert_eq!(
            gate.admit(path, &wrong_scope, issued_at),
            Err(RejectReason::NotAuthorized {
                scope: "scope:forbidden".to_owned(),
            })
        );

        // 7. FutureSkew (issued_at > now + max_future_skew).
        let future_err = gate.admit(path, &valid, issued_at - 11).unwrap_err();
        prop_assert!(future_err.is_freshness_error());
        prop_assert_eq!(future_err, RejectReason::FutureSkew);

        // 8. Stale (now > issued_at + max_age).
        let stale_err = gate.admit(path, &valid, issued_at + 61).unwrap_err();
        prop_assert!(stale_err.is_freshness_error());
        prop_assert_eq!(stale_err, RejectReason::Stale);

        // None of the rejections mutated gate state.
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
    }
}

#[test]
fn empty_gate_fails_closed_for_all_paths() {
    let sk = key_from_seed([5u8; 32]);
    let env = sign_envelope(&sk, "local", "world:x", b"hello", [1u8; 32], 100);
    let mut gate = IngestGate::new(
        Vec::new(),
        FreshnessWindow {
            max_age: 60,
            max_future_skew: 5,
        },
    );
    for path in IngressPath::ALL {
        assert_eq!(
            gate.admit(path, &env, 100),
            Err(RejectReason::UnknownSigner)
        );
    }
    assert_eq!(gate.admitted_count(), 0);
}
