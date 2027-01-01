//! Property-based tests for `id_sync::federation::slices::b32_ingest_gate` (Refs #10233).
//!
//! Covers `IngressPath` uniformity, `payload_digest` sensitivity, saturating
//! `FreshnessWindow` bounds, `Envelope::preimage` field binding, and all six
//! ordered checks of `IngestGate::admit` (presence, signer binding, signature
//! validity, semantic validation, scope authorization, freshness, and replay)
//! with all-or-nothing state isolation on refusal.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    Admission, ED25519_SIGNATURE_LEN, EventId, FreshnessWindow, IngestGate, IngressPath,
    LogicalTime, RejectReason, SignerAuthorization, payload_digest, sign_envelope,
};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

fn arb_scope() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9:_-]{0,15}"
}

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

fn make_auth(
    sk: &SigningKey,
    identity: &str,
    scopes: impl IntoIterator<Item = String>,
) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: sk.verifying_key().to_bytes(),
        scopes: scopes.into_iter().collect::<BTreeSet<String>>(),
    }
}

proptest! {
    #[test]
    fn prop_ingress_path_labels_unique_and_ordered(
        idx_a in 0usize..5usize,
        idx_b in 0usize..5usize,
    ) {
        let a = IngressPath::ALL[idx_a];
        let b = IngressPath::ALL[idx_b];
        prop_assert_eq!(idx_a.cmp(&idx_b), a.cmp(&b));
        prop_assert_eq!(idx_a == idx_b, a.as_str() == b.as_str());
        prop_assert!(!a.as_str().is_empty());
        prop_assert!(a.as_str().bytes().all(|c| c.is_ascii_lowercase()));
    }

    #[test]
    fn prop_payload_digest_deterministic_and_bit_sensitive(
        payload in prop::collection::vec(any::<u8>(), 1..256),
        bit_idx in 0u8..8u8,
    ) {
        let d1 = payload_digest(&payload);
        let d2 = payload_digest(&payload);
        prop_assert_eq!(d1, d2);

        let mut mutated = payload;
        mutated[0] ^= 1u8 << bit_idx;
        prop_assert_ne!(d1, payload_digest(&mutated));
    }

    #[test]
    fn prop_freshness_window_saturating_semantics(
        issued_at in any::<LogicalTime>(),
        now in any::<LogicalTime>(),
        max_age in any::<LogicalTime>(),
        max_future_skew in any::<LogicalTime>(),
    ) {
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let expected = issued_at <= now.saturating_add(max_future_skew)
            && now <= issued_at.saturating_add(max_age);
        prop_assert_eq!(win.is_within(issued_at, now), expected);
        prop_assert!(win.is_within(now, now));
    }

    #[test]
    fn prop_envelope_preimage_binds_every_signed_field(
        seed in any::<[u8; 32]>(),
        signer in arb_id(),
        scope in arb_scope(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        event_id in any::<EventId>(),
        issued_at in any::<LogicalTime>(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let env = sign_envelope(&sk, &signer, &scope, &payload, event_id, issued_at);
        let base = env.preimage();
        prop_assert!(base.starts_with(b"id-sync/b32-ingest-gate/v1"));
        prop_assert_eq!(&base, &env.preimage());

        let mut e_signer = env.clone();
        e_signer.signer.push('x');
        prop_assert_ne!(&base, &e_signer.preimage());

        let mut e_vk = env.clone();
        e_vk.verifying_key[0] ^= 1;
        prop_assert_ne!(&base, &e_vk.preimage());

        let mut e_scope = env.clone();
        e_scope.scope.push('x');
        prop_assert_ne!(&base, &e_scope.preimage());

        let mut e_digest = env.clone();
        e_digest.payload_digest[0] ^= 1;
        prop_assert_ne!(&base, &e_digest.preimage());

        let mut e_id = env.clone();
        e_id.event_id[0] ^= 1;
        prop_assert_ne!(&base, &e_id.preimage());

        let mut e_time = env.clone();
        e_time.issued_at = e_time.issued_at.wrapping_add(1);
        prop_assert_ne!(&base, &e_time.preimage());

        // Signature is outside the preimage.
        let mut e_sig = env;
        e_sig.signature = None;
        prop_assert_eq!(&base, &e_sig.preimage());
    }

    #[test]
    fn prop_valid_envelope_admitted_uniformly_across_paths(
        seed in any::<[u8; 32]>(),
        signer in arb_id(),
        scope in arb_scope(),
        payload in prop::collection::vec(any::<u8>(), 1..128),
        event_id in any::<EventId>(),
        issued_at in 1_000u64..100_000u64,
        age_delta in 0u64..60u64,
        path in arb_ingress_path(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let win = FreshnessWindow {
            max_age: 60,
            max_future_skew: 5,
        };
        let mut gate = IngestGate::new(vec![make_auth(&sk, &signer, [scope.clone()])], win);
        prop_assert_eq!(gate.signer_count(), 1);
        prop_assert_eq!(gate.freshness(), win);
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), None);

        let env = sign_envelope(&sk, &signer, &scope, &payload, event_id, issued_at);
        let now = issued_at.saturating_add(age_delta);
        let res = gate.admit(path, &env, now);
        prop_assert_eq!(
            res,
            Ok(Admission {
                signer,
                scope,
                event_id,
                path,
            })
        );
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&env.payload_digest));
    }

    #[test]
    fn prop_unsigned_and_unknown_signer_rejected_without_mutation(
        seed in any::<[u8; 32]>(),
        signer in arb_id(),
        scope in arb_scope(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        event_id in any::<EventId>(),
        now in 100u64..10_000u64,
        path in arb_ingress_path(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let win = FreshnessWindow {
            max_age: 60,
            max_future_skew: 5,
        };
        let mut empty_gate = IngestGate::new(Vec::new(), win);
        let mut env = sign_envelope(&sk, &signer, &scope, &payload, event_id, now);

        // Unknown signer fails closed on an empty signer table.
        prop_assert_eq!(
            empty_gate.admit(path, &env, now),
            Err(RejectReason::UnknownSigner)
        );
        prop_assert_eq!(empty_gate.admitted_count(), 0);
        prop_assert!(!empty_gate.is_admitted(&event_id));

        // Unsigned check precedes unknown signer check.
        env.signature = None;
        prop_assert_eq!(
            empty_gate.admit(path, &env, now),
            Err(RejectReason::Unsigned)
        );
        prop_assert_eq!(empty_gate.admitted_count(), 0);
    }

    #[test]
    fn prop_signer_mismatch_precedes_signature_and_semantic_checks(
        seed in any::<[u8; 32]>(),
        bound_id in arb_id(),
        claimed_id in arb_id(),
        event_id in any::<EventId>(),
        now in 100u64..10_000u64,
        path in arb_ingress_path(),
    ) {
        prop_assume!(bound_id != claimed_id);
        let sk = SigningKey::from_bytes(&seed);
        let win = FreshnessWindow {
            max_age: 60,
            max_future_skew: 5,
        };
        let mut gate = IngestGate::new(vec![make_auth(&sk, &bound_id, [String::from("s")])], win);

        // Empty payload/scope and corrupted signature, yet SignerMismatch fires first.
        let mut env = sign_envelope(&sk, &claimed_id, "", &[], event_id, now);
        env.signature = Some([0u8; ED25519_SIGNATURE_LEN]);
        prop_assert_eq!(
            gate.admit(path, &env, now),
            Err(RejectReason::SignerMismatch {
                claimed: claimed_id,
                bound_to: bound_id,
            })
        );
        prop_assert_eq!(gate.admitted_count(), 0);
    }

    #[test]
    fn prop_corrupted_signature_rejected_with_invalid_signature(
        seed in any::<[u8; 32]>(),
        signer in arb_id(),
        scope in arb_scope(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        event_id in any::<EventId>(),
        now in 100u64..10_000u64,
        sig_idx in 0usize..ED25519_SIGNATURE_LEN,
        sig_bit in 0u8..8u8,
        path in arb_ingress_path(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let win = FreshnessWindow {
            max_age: 60,
            max_future_skew: 5,
        };
        let mut gate = IngestGate::new(vec![make_auth(&sk, &signer, [scope.clone()])], win);

        let mut env = sign_envelope(&sk, &signer, &scope, &payload, event_id, now);
        if let Some(ref mut sig) = env.signature {
            sig[sig_idx] ^= 1u8 << sig_bit;
        }
        prop_assert_eq!(
            gate.admit(path, &env, now),
            Err(RejectReason::InvalidSignature)
        );
        prop_assert_eq!(gate.admitted_count(), 0);
    }

    #[test]
    fn prop_semantic_invalid_on_empty_or_mismatched_payload_or_scope(
        seed in any::<[u8; 32]>(),
        signer in arb_id(),
        scope in arb_scope(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        event_id in any::<EventId>(),
        now in 100u64..10_000u64,
        path in arb_ingress_path(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let win = FreshnessWindow {
            max_age: 60,
            max_future_skew: 5,
        };
        let mut gate = IngestGate::new(
            vec![make_auth(&sk, &signer, [scope.clone(), String::new()])],
            win,
        );

        let empty_payload = sign_envelope(&sk, &signer, &scope, &[], event_id, now);
        prop_assert_eq!(
            gate.admit(path, &empty_payload, now),
            Err(RejectReason::SemanticInvalid)
        );

        let empty_scope = sign_envelope(&sk, &signer, "", &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(path, &empty_scope, now),
            Err(RejectReason::SemanticInvalid)
        );

        let mut tampered_body = sign_envelope(&sk, &signer, &scope, &payload, event_id, now);
        tampered_body.payload[0] ^= 0xff;
        prop_assert_eq!(
            gate.admit(path, &tampered_body, now),
            Err(RejectReason::SemanticInvalid)
        );
        prop_assert_eq!(gate.admitted_count(), 0);
    }

    #[test]
    fn prop_unauthorized_scope_rejected(
        seed in any::<[u8; 32]>(),
        signer in arb_id(),
        allowed_scope in arb_scope(),
        denied_scope in arb_scope(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        event_id in any::<EventId>(),
        now in 100u64..10_000u64,
        path in arb_ingress_path(),
    ) {
        prop_assume!(allowed_scope != denied_scope);
        let sk = SigningKey::from_bytes(&seed);
        let win = FreshnessWindow {
            max_age: 60,
            max_future_skew: 5,
        };
        let mut gate = IngestGate::new(vec![make_auth(&sk, &signer, [allowed_scope])], win);
        let env = sign_envelope(&sk, &signer, &denied_scope, &payload, event_id, now);

        prop_assert_eq!(
            gate.admit(path, &env, now),
            Err(RejectReason::NotAuthorized {
                scope: denied_scope,
            })
        );
        prop_assert_eq!(gate.admitted_count(), 0);
    }

    #[test]
    fn prop_freshness_errors_and_cross_path_replay_rejection(
        seed in any::<[u8; 32]>(),
        signer in arb_id(),
        scope in arb_scope(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        event_id in any::<EventId>(),
        issued_at in 1_000u64..50_000u64,
        max_age in 1u64..300u64,
        max_future_skew in 0u64..60u64,
        first_path in arb_ingress_path(),
        replay_path in arb_ingress_path(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut gate = IngestGate::new(vec![make_auth(&sk, &signer, [scope.clone()])], win);
        let env = sign_envelope(&sk, &signer, &scope, &payload, event_id, issued_at);

        // Future skew rejected before admission.
        let too_early_now = issued_at.saturating_sub(max_future_skew).saturating_sub(1);
        if issued_at > too_early_now.saturating_add(max_future_skew) {
            let err = gate.admit(first_path, &env, too_early_now);
            prop_assert_eq!(err, Err(RejectReason::FutureSkew));
            prop_assert!(RejectReason::FutureSkew.is_freshness_error());
            prop_assert!(!RejectReason::FutureSkew.is_replay());
        }

        // Stale rejected before admission.
        let too_late_now = issued_at.saturating_add(max_age).saturating_add(1);
        let stale_err = gate.admit(first_path, &env, too_late_now);
        prop_assert_eq!(stale_err, Err(RejectReason::Stale));
        prop_assert!(RejectReason::Stale.is_freshness_error());
        prop_assert!(!RejectReason::Stale.is_replay());
        prop_assert_eq!(gate.admitted_count(), 0);

        // Fresh admission succeeds.
        prop_assert!(gate.admit(first_path, &env, issued_at).is_ok());
        prop_assert_eq!(gate.admitted_count(), 1);

        // Re-submitting the same event_id on any ingress path is rejected as Replay.
        let replay_err = gate.admit(replay_path, &env, issued_at);
        prop_assert_eq!(replay_err, Err(RejectReason::Replay));
        prop_assert!(RejectReason::Replay.is_replay());
        prop_assert!(!RejectReason::Replay.is_freshness_error());
        prop_assert_eq!(gate.admitted_count(), 1);

        // Freshness check still precedes replay check for an already-admitted event_id.
        prop_assert_eq!(
            gate.admit(replay_path, &env, too_late_now),
            Err(RejectReason::Stale)
        );
    }

    #[test]
    fn prop_reject_reason_display_nonempty(
        claimed in arb_id(),
        bound_to in arb_id(),
        scope in arb_scope(),
    ) {
        let variants = [
            RejectReason::Unsigned,
            RejectReason::UnknownSigner,
            RejectReason::SignerMismatch {
                claimed: claimed.clone(),
                bound_to: bound_to.clone(),
            },
            RejectReason::InvalidSignature,
            RejectReason::SemanticInvalid,
            RejectReason::NotAuthorized {
                scope: scope.clone(),
            },
            RejectReason::Stale,
            RejectReason::FutureSkew,
            RejectReason::Replay,
        ];
        for reason in &variants {
            let rendered = format!("{reason}");
            prop_assert!(!rendered.is_empty());
        }
        let mismatch_rendered = format!("{}", variants[2]);
        prop_assert!(mismatch_rendered.contains(&claimed));
        prop_assert!(mismatch_rendered.contains(&bound_to));
        let scope_rendered = format!("{}", variants[5]);
        prop_assert!(scope_rendered.contains(&scope));
    }
}
