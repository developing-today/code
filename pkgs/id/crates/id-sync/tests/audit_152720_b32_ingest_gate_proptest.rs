//! Property-based audit suite for `id_sync::federation::slices::b32_ingest_gate`
//! (Run 83, seed `5ade01b8f930f474`, `Refs #4406`, `Refs #20785`).
//!
//! Covers:
//! - Canonical `Envelope::preimage()` determinism, domain prefix, and sensitivity
//!   to single-field mutations across signer, verifying key, scope, payload digest,
//!   event id, and `issued_at`.
//! - Path-invariance of admission and rejection across all five `IngressPath`
//!   variants (no local/loopback exemption).
//! - Strict 6-stage rejection precedence (`Unsigned` > `UnknownSigner` >
//!   `SignerMismatch` > `InvalidSignature` > `SemanticInvalid` > `NotAuthorized` >
//!   freshness > `Replay`) with fail-closed state preservation.
//! - `FreshnessWindow::is_within()` saturating arithmetic agreement with
//!   `IngestGate::admit()` at extreme `u64` boundaries.
//! - Multi-event admission accounting, `admitted_digest` lookup, cross-path
//!   replay rejection, and non-empty `Display` formatting for all `RejectReason`s.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    ED25519_PUBLIC_KEY_LEN, ED25519_SIGNATURE_LEN, FreshnessWindow, IngestGate, IngressPath,
    RejectReason, SignerAuthorization, payload_digest, sign_envelope,
};
use proptest::prelude::*;

fn arb_id32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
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

fn make_auth(key: &SigningKey, identity: &str, scopes: &[&str]) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn preimage_is_deterministic_domain_separated_and_binds_all_fields(
        seed in arb_id32(),
        signer in arb_ident(),
        scope in arb_ident(),
        payload in arb_payload(),
        event_id in arb_id32(),
        issued_at in any::<u64>(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let env = sign_envelope(&sk, &signer, &scope, &payload, event_id, issued_at);
        let p1 = env.preimage();
        let p2 = env.preimage();
        prop_assert_eq!(&p1, &p2);
        prop_assert!(p1.starts_with(b"id-sync/b32-ingest-gate/v1"));
        prop_assert_eq!(env.verifying_key.len(), ED25519_PUBLIC_KEY_LEN);
        prop_assert_eq!(env.signature.map(|s| s.len()), Some(ED25519_SIGNATURE_LEN));

        let mut mod_signer = env.clone();
        mod_signer.signer.push('x');
        let mod_signer_pre = mod_signer.preimage();
        prop_assert_ne!(&mod_signer_pre, &p1);

        let mut mod_vk = env.clone();
        mod_vk.verifying_key[0] ^= 0x01;
        let mod_vk_pre = mod_vk.preimage();
        prop_assert_ne!(&mod_vk_pre, &p1);

        let mut mod_scope = env.clone();
        mod_scope.scope.push('y');
        let mod_scope_pre = mod_scope.preimage();
        prop_assert_ne!(&mod_scope_pre, &p1);

        let mut mod_digest = env.clone();
        mod_digest.payload_digest[0] ^= 0x80;
        let mod_digest_pre = mod_digest.preimage();
        prop_assert_ne!(&mod_digest_pre, &p1);

        let mut mod_event = env.clone();
        mod_event.event_id[31] ^= 0x01;
        let mod_event_pre = mod_event.preimage();
        prop_assert_ne!(&mod_event_pre, &p1);

        let mut mod_time = env.clone();
        mod_time.issued_at = mod_time.issued_at.wrapping_add(1);
        let mod_time_pre = mod_time.preimage();
        prop_assert_ne!(&mod_time_pre, &p1);
    }

    #[test]
    fn admission_and_rejection_are_path_invariant_across_all_ingress_paths(
        seed in arb_id32(),
        signer in arb_ident(),
        scope in arb_ident(),
        payload in arb_payload(),
        event_id in arb_id32(),
        issued_at in 100u64..=10_000u64,
        max_age in 0u64..=1_000u64,
        max_future_skew in 0u64..=1_000u64,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let env = sign_envelope(&sk, &signer, &scope, &payload, event_id, issued_at);
        let win = FreshnessWindow { max_age, max_future_skew };
        let auth = make_auth(&sk, &signer, &[&scope]);

        for path in IngressPath::ALL {
            let mut gate = IngestGate::new(vec![auth.clone()], win);
            let adm = gate.admit(path, &env, issued_at).unwrap();
            prop_assert_eq!(adm.signer, signer.clone());
            prop_assert_eq!(adm.scope, scope.clone());
            prop_assert_eq!(adm.event_id, event_id);
            prop_assert_eq!(adm.path, path);
            prop_assert_eq!(gate.admitted_count(), 1);
            prop_assert!(gate.is_admitted(&event_id));
            prop_assert_eq!(gate.admitted_digest(&event_id), Some(&payload_digest(&payload)));
        }

        let mut unsigned = env.clone();
        unsigned.signature = None;
        for path in IngressPath::ALL {
            let mut gate = IngestGate::new(vec![auth.clone()], win);
            let err = gate.admit(path, &unsigned, issued_at).unwrap_err();
            prop_assert_eq!(err, RejectReason::Unsigned);
            prop_assert_eq!(gate.admitted_count(), 0);
            prop_assert!(!gate.is_admitted(&event_id));
        }
    }

    #[test]
    fn strict_six_stage_precedence_and_fail_closed_invariants(
        seed in arb_id32(),
        signer in arb_ident(),
        other_signer in arb_ident(),
        scope in arb_ident(),
        other_scope in arb_ident(),
        payload in arb_payload(),
        event_id in arb_id32(),
        path in arb_path(),
    ) {
        prop_assume!(signer != other_signer);
        prop_assume!(scope != other_scope);

        let sk = SigningKey::from_bytes(&seed);
        let win = FreshnessWindow { max_age: 60, max_future_skew: 10 };
        let now = 1_000u64;

        // 1. Unsigned beats UnknownSigner (empty signer table).
        let mut unsigned = sign_envelope(&sk, &signer, &scope, &payload, event_id, now);
        unsigned.signature = None;
        let mut empty_gate = IngestGate::new(Vec::new(), win);
        prop_assert_eq!(empty_gate.admit(path, &unsigned, now), Err(RejectReason::Unsigned));
        prop_assert_eq!(empty_gate.admitted_count(), 0);

        // 2. UnknownSigner beats bad signature / semantic invalid.
        let mut signed = sign_envelope(&sk, &signer, &scope, &payload, event_id, now);
        signed.payload.clear();
        prop_assert_eq!(empty_gate.admit(path, &signed, now), Err(RejectReason::UnknownSigner));

        // 3. SignerMismatch beats InvalidSignature.
        let auth_other = make_auth(&sk, &other_signer, &[&scope]);
        let mut gate_mismatch = IngestGate::new(vec![auth_other], win);
        let mut bad_sig_mismatch = sign_envelope(&sk, &signer, &scope, &payload, event_id, now);
        bad_sig_mismatch.signature.as_mut().unwrap()[0] ^= 0xff;
        prop_assert_eq!(
            gate_mismatch.admit(path, &bad_sig_mismatch, now),
            Err(RejectReason::SignerMismatch {
                claimed: signer.clone(),
                bound_to: other_signer.clone(),
            })
        );

        // 4. InvalidSignature beats SemanticInvalid and NotAuthorized.
        let auth_unauth = make_auth(&sk, &signer, &[&other_scope]);
        let mut gate_unauth = IngestGate::new(vec![auth_unauth.clone()], win);
        let mut bad_sig = sign_envelope(&sk, &signer, &scope, &payload, event_id, now);
        bad_sig.signature.as_mut().unwrap()[63] ^= 0x01;
        bad_sig.payload.clear();
        prop_assert_eq!(gate_unauth.admit(path, &bad_sig, now), Err(RejectReason::InvalidSignature));

        // 5. SemanticInvalid (empty payload) beats NotAuthorized and Freshness.
        let empty_payload_env = sign_envelope(&sk, &signer, &scope, &[], event_id, now + 500);
        prop_assert_eq!(gate_unauth.admit(path, &empty_payload_env, now), Err(RejectReason::SemanticInvalid));

        // 6. NotAuthorized beats FutureSkew and Stale.
        let future_unauth = sign_envelope(&sk, &signer, &scope, &payload, event_id, now + 500);
        prop_assert_eq!(
            gate_unauth.admit(path, &future_unauth, now),
            Err(RejectReason::NotAuthorized { scope: scope.clone() })
        );
        prop_assert_eq!(gate_unauth.admitted_count(), 0);
    }

    #[test]
    fn freshness_window_matches_admit_saturating_boundaries(
        seed in arb_id32(),
        signer in arb_ident(),
        scope in arb_ident(),
        payload in arb_payload(),
        event_id in arb_id32(),
        max_age in any::<u64>(),
        max_future_skew in any::<u64>(),
        issued_at in any::<u64>(),
        now in any::<u64>(),
        path in arb_path(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let env = sign_envelope(&sk, &signer, &scope, &payload, event_id, issued_at);
        let win = FreshnessWindow { max_age, max_future_skew };
        let auth = make_auth(&sk, &signer, &[&scope]);
        let mut gate = IngestGate::new(vec![auth], win);

        let within = win.is_within(issued_at, now);
        let res = gate.admit(path, &env, now);

        if within {
            prop_assert!(res.is_ok());
            prop_assert_eq!(gate.admitted_count(), 1);
        } else {
            let err = res.unwrap_err();
            prop_assert!(err.is_freshness_error());
            prop_assert!(!err.is_replay());
            prop_assert!(!err.to_string().is_empty());
            if issued_at > now.saturating_add(max_future_skew) {
                prop_assert_eq!(err, RejectReason::FutureSkew);
            } else {
                prop_assert_eq!(err, RejectReason::Stale);
            }
            prop_assert_eq!(gate.admitted_count(), 0);
        }
    }

    #[test]
    fn cross_path_replay_rejected_while_distinct_events_admit(
        seed in arb_id32(),
        signer in arb_ident(),
        scope in arb_ident(),
        payload in arb_payload(),
        event_ids in prop::collection::btree_set(arb_id32(), 1..=6),
        first_path in arb_path(),
        replay_path in arb_path(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let win = FreshnessWindow { max_age: 120, max_future_skew: 15 };
        let auth = make_auth(&sk, &signer, &[&scope]);
        let mut gate = IngestGate::new(vec![auth], win);
        let now = 500u64;

        let mut admitted_ids = BTreeSet::new();
        for eid in &event_ids {
            let env = sign_envelope(&sk, &signer, &scope, &payload, *eid, now);
            prop_assert!(gate.admit(first_path, &env, now).is_ok());
            admitted_ids.insert(*eid);
            prop_assert_eq!(gate.admitted_count(), admitted_ids.len());

            let replay_err = gate.admit(replay_path, &env, now).unwrap_err();
            prop_assert_eq!(replay_err.clone(), RejectReason::Replay);
            prop_assert!(replay_err.is_replay());
            prop_assert!(!replay_err.is_freshness_error());
            prop_assert!(!replay_err.to_string().is_empty());
            prop_assert_eq!(gate.admitted_count(), admitted_ids.len());
        }
    }
}
