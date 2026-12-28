//! Property-based audit suite for B32 universal signed ingest gate (#10233).
//!
//! Covers:
//! - Universal path parity across `IngressPath::ALL` (no path-based exemption).
//! - Saturating `FreshnessWindow::is_within` arithmetic up to `u64::MAX`.
//! - Signature presence, signer binding, preimage tamper detection, semantic
//!   validation, scope authorization, freshness bounds, and replay rejection.
//! - Fail-closed empty signer table and all-or-nothing state preservation on reject.
//! - `RejectReason` classification predicates and non-empty `Display` formatting.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
mod b32;

use std::collections::BTreeSet;

use b32::{
    EventId, FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization,
    payload_digest, sign_envelope,
};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_path() -> impl Strategy<Value = IngressPath> {
    prop::sample::select(IngressPath::ALL.to_vec())
}

fn make_gate(seed: u8, identity: &str, scopes: &[&str], freshness: FreshnessWindow) -> IngestGate {
    let auth = SignerAuthorization {
        identity: identity.to_string(),
        verifying_key: key(seed).verifying_key().to_bytes(),
        scopes: scopes
            .iter()
            .map(|s| (*s).to_string())
            .collect::<BTreeSet<_>>(),
    };
    IngestGate::new(vec![auth], freshness)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn freshness_window_is_within_uses_saturating_bounds_without_overflow(
        issued_at in prop::num::u64::ANY,
        now in prop::num::u64::ANY,
        max_age in prop::num::u64::ANY,
        max_future_skew in prop::num::u64::ANY,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let expected = issued_at <= now.saturating_add(max_future_skew)
            && now <= issued_at.saturating_add(max_age);
        prop_assert_eq!(window.is_within(issued_at, now), expected);
    }

    #[test]
    fn all_ingress_paths_enforce_identical_admission_and_replay_rules(
        event_id in arb_bytes32(),
        payload in prop::collection::vec(any::<u8>(), 1..128),
        issued_at in 100u64..1_000_000,
        skew in 0u64..60,
        path_a in arb_path(),
        path_b in arb_path(),
    ) {
        let freshness = FreshnessWindow {
            max_age: 300,
            max_future_skew: 60,
        };
        let env = sign_envelope(&key(11), "node:alice", "sync/data", &payload, event_id, issued_at);
        let now = issued_at.saturating_add(skew);

        // Fresh valid envelope is admitted on any path, and replaying on any path fails with Replay.
        let mut gate = make_gate(11, "node:alice", &["sync/data"], freshness);
        prop_assert_eq!(gate.signer_count(), 1);
        prop_assert_eq!(gate.freshness(), freshness);
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), None);

        let admission = gate.admit(path_a, &env, now).unwrap();
        prop_assert_eq!(admission.signer, "node:alice");
        prop_assert_eq!(admission.scope, "sync/data");
        prop_assert_eq!(admission.event_id, event_id);
        prop_assert_eq!(admission.path, path_a);
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&payload_digest(&payload)));

        let replay = gate.admit(path_b, &env, now);
        prop_assert_eq!(replay, Err(RejectReason::Replay));
        prop_assert_eq!(gate.admitted_count(), 1);
    }

    #[test]
    fn failed_checks_are_all_or_nothing_across_every_ingress_path(
        event_id in arb_bytes32(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in 1_000u64..1_000_000,
        path in arb_path(),
        flip in any::<u8>().prop_filter("non-zero xor", |b| *b != 0),
    ) {
        let freshness = FreshnessWindow {
            max_age: 100,
            max_future_skew: 30,
        };
        let mut gate = make_gate(11, "node:alice", &["sync/data"], freshness);
        let valid_env =
            sign_envelope(&key(11), "node:alice", "sync/data", &payload, event_id, issued_at);

        // 1. Unsigned envelope -> Unsigned.
        let mut unsigned = valid_env.clone();
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, issued_at), Err(RejectReason::Unsigned));

        // 2. Empty signer table fails closed -> UnknownSigner.
        let mut empty_gate = IngestGate::new(vec![], freshness);
        prop_assert_eq!(
            empty_gate.admit(path, &valid_env, issued_at),
            Err(RejectReason::UnknownSigner)
        );
        prop_assert_eq!(empty_gate.admitted_count(), 0);

        // 3. SignerMismatch: key(11) bound to node:alice, envelope claims node:mallory.
        let wrong_id =
            sign_envelope(&key(11), "node:mallory", "sync/data", &payload, event_id, issued_at);
        prop_assert_eq!(
            gate.admit(path, &wrong_id, issued_at),
            Err(RejectReason::SignerMismatch {
                claimed: "node:mallory".to_string(),
                bound_to: "node:alice".to_string(),
            })
        );

        // 4. InvalidSignature when signature byte is flipped.
        let mut bad_sig = valid_env.clone();
        if let Some(sig) = bad_sig.signature.as_mut() {
            sig[0] ^= flip;
        }
        prop_assert_eq!(
            gate.admit(path, &bad_sig, issued_at),
            Err(RejectReason::InvalidSignature)
        );

        // 5. SemanticInvalid when payload bytes are mutated after signing (digest mismatch).
        let mut bad_payload = valid_env.clone();
        bad_payload.payload[0] ^= flip;
        prop_assert_eq!(
            gate.admit(path, &bad_payload, issued_at),
            Err(RejectReason::SemanticInvalid)
        );

        // 6. SemanticInvalid when payload is empty.
        let empty_payload =
            sign_envelope(&key(11), "node:alice", "sync/data", &[], event_id, issued_at);
        prop_assert_eq!(
            gate.admit(path, &empty_payload, issued_at),
            Err(RejectReason::SemanticInvalid)
        );

        // 7. NotAuthorized when signer lacks scope.
        let unauth = sign_envelope(
            &key(11),
            "node:alice",
            "sync/forbidden",
            &payload,
            event_id,
            issued_at,
        );
        prop_assert_eq!(
            gate.admit(path, &unauth, issued_at),
            Err(RejectReason::NotAuthorized {
                scope: "sync/forbidden".to_string(),
            })
        );

        // 8. FutureSkew and Stale freshness rejections.
        prop_assert_eq!(
            gate.admit(path, &valid_env, issued_at - 31),
            Err(RejectReason::FutureSkew)
        );
        prop_assert_eq!(
            gate.admit(path, &valid_env, issued_at + 101),
            Err(RejectReason::Stale)
        );

        // All rejections left gate state untouched.
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
    }

    #[test]
    fn reject_reason_predicates_and_display_are_consistent(
        event_id in arb_bytes32(),
    ) {
        let _id: EventId = event_id;
        let reasons = [
            RejectReason::Unsigned,
            RejectReason::UnknownSigner,
            RejectReason::SignerMismatch {
                claimed: "a".to_string(),
                bound_to: "b".to_string(),
            },
            RejectReason::InvalidSignature,
            RejectReason::SemanticInvalid,
            RejectReason::NotAuthorized {
                scope: "s".to_string(),
            },
            RejectReason::Stale,
            RejectReason::FutureSkew,
            RejectReason::Replay,
        ];
        for r in &reasons {
            prop_assert!(!r.to_string().is_empty());
            prop_assert_eq!(r.is_replay(), matches!(r, RejectReason::Replay));
            prop_assert_eq!(
                r.is_freshness_error(),
                matches!(r, RejectReason::Stale | RejectReason::FutureSkew)
            );
        }
        for p in IngressPath::ALL {
            prop_assert!(!p.as_str().is_empty());
        }
    }
}
