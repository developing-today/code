#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `federation::slices::b32_ingest_gate` (Run 149).
//!
//! Covers freshness window saturating bounds, canonical preimage field binding,
//! path-invariant admission across all `IngressPath` variants, fail-closed
//! rejection precedence, and all-or-nothing state isolation on rejected envelopes.

#[allow(dead_code)]
#[path = "../src/federation/slices/b32_ingest_gate.rs"]
mod b32;

use std::collections::BTreeSet;

use b32::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, payload_digest,
    sign_envelope,
};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

fn non_empty_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,23}".prop_map(String::from)
}

fn non_empty_payload() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..=96)
}

fn ingress_path_strategy() -> impl Strategy<Value = IngressPath> {
    (0..IngressPath::ALL.len()).prop_map(|idx| IngressPath::ALL[idx])
}

fn make_gate(
    signing_key: &SigningKey,
    identity: &str,
    scopes: &[&str],
    freshness: FreshnessWindow,
) -> IngestGate {
    let auth = SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: signing_key.verifying_key().to_bytes(),
        scopes: scopes
            .iter()
            .map(|s| (*s).to_owned())
            .collect::<BTreeSet<_>>(),
    };
    IngestGate::new(vec![auth], freshness)
}

proptest! {
    #[test]
    fn freshness_window_is_within_matches_saturating_bounds(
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

    #[test]
    fn preimage_is_deterministic_and_binds_all_signed_fields(
        key_seed in any::<[u8; 32]>(),
        signer in non_empty_ident(),
        scope in non_empty_ident(),
        payload in non_empty_payload(),
        event_id in any::<[u8; 32]>(),
        issued_at in any::<u64>(),
    ) {
        let sk = SigningKey::from_bytes(&key_seed);
        let env = sign_envelope(&sk, &signer, &scope, &payload, event_id, issued_at);
        let base = env.preimage();
        prop_assert_eq!(&base, &env.preimage());
        prop_assert!(base.starts_with(b"id-sync/b32-ingest-gate/v1"));

        let mut mod_signer = env.clone();
        mod_signer.signer.push('x');
        prop_assert_ne!(mod_signer.preimage(), base.clone());

        let mut mod_key = env.clone();
        mod_key.verifying_key[0] ^= 0x01;
        prop_assert_ne!(mod_key.preimage(), base.clone());

        let mut mod_scope = env.clone();
        mod_scope.scope.push('y');
        prop_assert_ne!(mod_scope.preimage(), base.clone());

        let mut mod_digest = env.clone();
        mod_digest.payload_digest[0] ^= 0x80;
        prop_assert_ne!(mod_digest.preimage(), base.clone());

        let mut mod_event = env.clone();
        mod_event.event_id[0] ^= 0x01;
        prop_assert_ne!(mod_event.preimage(), base.clone());

        let mut mod_time = env;
        mod_time.issued_at = mod_time.issued_at.wrapping_add(1);
        prop_assert_ne!(mod_time.preimage(), base);
    }

    #[test]
    fn valid_envelope_admitted_across_all_ingress_paths_and_replay_rejected(
        key_seed in any::<[u8; 32]>(),
        signer in non_empty_ident(),
        scope in non_empty_ident(),
        payload in non_empty_payload(),
        event_id in any::<[u8; 32]>(),
        issued_at in 1000u64..=1_000_000u64,
        max_age in 0u64..=500u64,
        max_future_skew in 0u64..=500u64,
        age_offset in 0u64..=500u64,
        path in ingress_path_strategy(),
        replay_path in ingress_path_strategy(),
    ) {
        let sk = SigningKey::from_bytes(&key_seed);
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut gate = make_gate(&sk, &signer, &[&scope], win);
        prop_assert_eq!(gate.signer_count(), 1);
        prop_assert_eq!(gate.freshness(), win);

        let now = issued_at.saturating_add(age_offset.min(max_age));
        let env = sign_envelope(&sk, &signer, &scope, &payload, event_id, issued_at);
        let expected_digest = payload_digest(&payload);

        let admitted = gate.admit(path, &env, now).unwrap();
        prop_assert_eq!(admitted.signer, signer);
        prop_assert_eq!(admitted.scope, scope);
        prop_assert_eq!(admitted.event_id, event_id);
        prop_assert_eq!(admitted.path, path);
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&expected_digest));

        let replay = gate.admit(replay_path, &env, now).unwrap_err();
        prop_assert_eq!(replay.clone(), RejectReason::Replay);
        prop_assert!(replay.is_replay());
        prop_assert!(!replay.is_freshness_error());
        prop_assert_eq!(gate.admitted_count(), 1);
    }

    #[test]
    fn signature_and_identity_rejections_fail_closed_without_mutating_state(
        key_seed in any::<[u8; 32]>(),
        signer in non_empty_ident(),
        scope in non_empty_ident(),
        payload in non_empty_payload(),
        event_id in any::<[u8; 32]>(),
        issued_at in 100u64..=10_000u64,
        sig_byte_idx in 0usize..64usize,
        sig_flip_mask in 1u8..=u8::MAX,
        path in ingress_path_strategy(),
    ) {
        let sk = SigningKey::from_bytes(&key_seed);
        let win = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };

        // 1. Unsigned takes precedence even on an empty signer table.
        let mut empty_gate = IngestGate::new(Vec::new(), win);
        let mut unsigned = sign_envelope(&sk, &signer, &scope, &payload, event_id, issued_at);
        unsigned.signature = None;
        prop_assert_eq!(
            empty_gate.admit(path, &unsigned, issued_at),
            Err(RejectReason::Unsigned)
        );
        prop_assert_eq!(empty_gate.admitted_count(), 0);

        // 2. Unknown signer fails closed.
        let valid = sign_envelope(&sk, &signer, &scope, &payload, event_id, issued_at);
        prop_assert_eq!(
            empty_gate.admit(path, &valid, issued_at),
            Err(RejectReason::UnknownSigner)
        );
        prop_assert_eq!(empty_gate.admitted_count(), 0);

        // 3. Signer mismatch when key is bound to another identity.
        let bound_identity = format!("{signer}-bound");
        let mut bound_gate = make_gate(&sk, &bound_identity, &[&scope], win);
        prop_assert_eq!(
            bound_gate.admit(path, &valid, issued_at),
            Err(RejectReason::SignerMismatch {
                claimed: signer.clone(),
                bound_to: bound_identity,
            })
        );
        prop_assert_eq!(bound_gate.admitted_count(), 0);

        // 4. Corrupted signature byte fails with InvalidSignature.
        let mut gate = make_gate(&sk, &signer, &[&scope], win);
        let mut bad_sig = valid;
        if let Some(ref mut sig) = bad_sig.signature {
            sig[sig_byte_idx] ^= sig_flip_mask;
        }
        prop_assert_eq!(
            gate.admit(path, &bad_sig, issued_at),
            Err(RejectReason::InvalidSignature)
        );
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
    }

    #[test]
    fn semantic_auth_and_freshness_rejections_leave_state_unchanged(
        key_seed in any::<[u8; 32]>(),
        signer in non_empty_ident(),
        scope in non_empty_ident(),
        payload in non_empty_payload(),
        event_id in any::<[u8; 32]>(),
        now in 10_000u64..=100_000u64,
        max_age in 1u64..=1_000u64,
        max_future_skew in 1u64..=1_000u64,
        extra_skew in 1u64..=500u64,
        path in ingress_path_strategy(),
    ) {
        let sk = SigningKey::from_bytes(&key_seed);
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut gate = make_gate(&sk, &signer, &[&scope], win);

        // Empty payload -> SemanticInvalid.
        let empty_payload_env = sign_envelope(&sk, &signer, &scope, &[], event_id, now);
        prop_assert_eq!(
            gate.admit(path, &empty_payload_env, now),
            Err(RejectReason::SemanticInvalid)
        );

        // Empty scope -> SemanticInvalid.
        let empty_scope_env = sign_envelope(&sk, &signer, "", &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(path, &empty_scope_env, now),
            Err(RejectReason::SemanticInvalid)
        );

        // Tampered payload bytes after signing -> SemanticInvalid (digest mismatch).
        let mut tampered_payload = sign_envelope(&sk, &signer, &scope, &payload, event_id, now);
        tampered_payload.payload[0] ^= 0xFF;
        prop_assert_eq!(
            gate.admit(path, &tampered_payload, now),
            Err(RejectReason::SemanticInvalid)
        );

        // Unauthorized scope -> NotAuthorized.
        let other_scope = format!("{scope}-unauth");
        let unauth_env = sign_envelope(&sk, &signer, &other_scope, &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(path, &unauth_env, now),
            Err(RejectReason::NotAuthorized { scope: other_scope })
        );

        // Future skew -> FutureSkew.
        let future_ts = now.saturating_add(max_future_skew).saturating_add(extra_skew);
        let future_env = sign_envelope(&sk, &signer, &scope, &payload, event_id, future_ts);
        let future_err = gate.admit(path, &future_env, now).unwrap_err();
        prop_assert_eq!(future_err.clone(), RejectReason::FutureSkew);
        prop_assert!(future_err.is_freshness_error());
        prop_assert!(!future_err.is_replay());

        // Stale -> Stale.
        let stale_ts = now.saturating_sub(max_age).saturating_sub(extra_skew);
        let stale_env = sign_envelope(&sk, &signer, &scope, &payload, event_id, stale_ts);
        let stale_err = gate.admit(path, &stale_env, now).unwrap_err();
        prop_assert_eq!(stale_err.clone(), RejectReason::Stale);
        prop_assert!(stale_err.is_freshness_error());
        prop_assert!(!stale_err.is_replay());

        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
    }

    #[test]
    fn distinct_events_admit_monotonically(
        key_seed in any::<[u8; 32]>(),
        signer in non_empty_ident(),
        scope in non_empty_ident(),
        payloads in prop::collection::vec(non_empty_payload(), 1..=8),
    ) {
        let sk = SigningKey::from_bytes(&key_seed);
        let win = FreshnessWindow {
            max_age: 120,
            max_future_skew: 10,
        };
        let mut gate = make_gate(&sk, &signer, &[&scope], win);

        for (idx, payload) in payloads.iter().enumerate() {
            let mut event_id = [0u8; 32];
            event_id[0] = u8::try_from(idx).unwrap();
            let path = IngressPath::ALL[idx % IngressPath::ALL.len()];
            let env = sign_envelope(&sk, &signer, &scope, payload, event_id, 500);
            let adm = gate.admit(path, &env, 500).unwrap();
            prop_assert_eq!(adm.event_id, event_id);
            prop_assert_eq!(gate.admitted_count(), idx + 1);
            prop_assert_eq!(
                gate.admitted_digest(&event_id),
                Some(&payload_digest(payload))
            );
        }
    }
}

#[test]
fn reject_reason_display_strings_are_non_empty() {
    let variants = [
        RejectReason::Unsigned,
        RejectReason::UnknownSigner,
        RejectReason::SignerMismatch {
            claimed: "a".to_owned(),
            bound_to: "b".to_owned(),
        },
        RejectReason::InvalidSignature,
        RejectReason::SemanticInvalid,
        RejectReason::NotAuthorized {
            scope: "s".to_owned(),
        },
        RejectReason::Stale,
        RejectReason::FutureSkew,
        RejectReason::Replay,
    ];
    for reason in variants {
        assert!(!reason.to_string().is_empty());
    }
}
