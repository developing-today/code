//! Property-based audit suite for `id_sync::federation::slices::b32_ingest_gate`
//! (Run 205, Refs #10233, Refs #9110).
//!
//! Covers:
//! - `FreshnessWindow::is_within` saturating boundary semantics across `0..=u64::MAX`.
//! - `IngressPath::ALL` label stability and universal path parity (no local/loopback bypass).
//! - `Envelope::preimage` domain prefix, determinism, field-mutation sensitivity, and
//!   length-prefixed boundary framing against signer/scope concatenation smuggling.
//! - Ordered 6-stage fail-closed validation precedence (`Unsigned` -> `UnknownSigner` ->
//!   `SignerMismatch` -> `InvalidSignature` -> `SemanticInvalid` -> `NotAuthorized` ->
//!   `FutureSkew` / `Stale` -> `Replay`) with zero state mutation on every refusal.
//! - Cross-path replay protection and `admitted_count` / `admitted_digest` accounting.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    Admission, ED25519_PUBLIC_KEY_LEN, ED25519_SIGNATURE_LEN, FreshnessWindow, IngestGate,
    IngressPath, RejectReason, SignerAuthorization, payload_digest, sign_envelope,
};
use proptest::prelude::*;

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

fn arb_time() -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(0_u64),
        Just(1_u64),
        Just(u64::MAX - 1),
        Just(u64::MAX),
        any::<u64>(),
    ]
}

fn make_auth(key: &SigningKey, identity: &str, scopes: &[&str]) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        scopes: scopes
            .iter()
            .map(|scope| (*scope).to_owned())
            .collect::<BTreeSet<_>>(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn freshness_window_saturating_bounds_and_ingress_labels(
        max_age in arb_time(),
        max_future_skew in arb_time(),
        issued_at in arb_time(),
        now in arb_time(),
    ) {
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let expected = issued_at <= now.saturating_add(max_future_skew)
            && now <= issued_at.saturating_add(max_age);
        prop_assert_eq!(win.is_within(issued_at, now), expected);

        let labels: BTreeSet<&str> = IngressPath::ALL.iter().map(|p| p.as_str()).collect();
        prop_assert_eq!(labels.len(), IngressPath::ALL.len());
        for label in labels {
            prop_assert!(!label.is_empty());
        }
    }

    #[test]
    fn envelope_preimage_domain_and_field_binding_resist_smuggling(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        issued_at in 1_u64..=100_000_u64,
        prefix in "[a-z]{1,8}",
        mid in "[a-z]{1,4}",
        suffix in "[a-z]{1,8}",
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let env = sign_envelope(&sk, &prefix, &suffix, &payload, event_id, issued_at);
        let preimage = env.preimage();
        prop_assert!(preimage.starts_with(b"id-sync/b32-ingest-gate/v1"));
        prop_assert_eq!(preimage.clone(), env.preimage());

        // Length-prefix framing prevents shifting characters between signer and scope.
        let signer_a = format!("{prefix}{mid}");
        let scope_b = format!("{mid}{suffix}");
        let env_a = sign_envelope(&sk, &signer_a, &suffix, &payload, event_id, issued_at);
        let env_b = sign_envelope(&sk, &prefix, &scope_b, &payload, event_id, issued_at);
        prop_assert_ne!(env_a.preimage(), env_b.preimage());

        // Mutating each signed field strictly alters the preimage.
        let mut flipped_vk = env.clone();
        flipped_vk.verifying_key[0] ^= 0x01;
        prop_assert_ne!(preimage.clone(), flipped_vk.preimage());

        let mut flipped_digest = env.clone();
        flipped_digest.payload_digest[0] ^= 0x01;
        prop_assert_ne!(preimage.clone(), flipped_digest.preimage());

        let mut flipped_event = env.clone();
        flipped_event.event_id[0] ^= 0x01;
        prop_assert_ne!(preimage.clone(), flipped_event.preimage());

        let mut flipped_time = env;
        flipped_time.issued_at = issued_at.wrapping_add(1);
        prop_assert_ne!(preimage, flipped_time.preimage());
    }

    #[test]
    fn universal_path_parity_and_cross_path_replay_isolation(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        issued_at in 500_u64..=10_000_u64,
        max_age in 10_u64..=300_u64,
        max_future_skew in 0_u64..=60_u64,
        first_path in arb_ingress_path(),
        replay_path in arb_ingress_path(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let env = sign_envelope(&sk, "node-a", "sync/write", &payload, event_id, issued_at);
        let digest = payload_digest(&payload);

        // Empty gate always fails closed on every path.
        let mut empty_gate = IngestGate::new(Vec::new(), freshness);
        prop_assert_eq!(empty_gate.signer_count(), 0);
        prop_assert_eq!(empty_gate.freshness(), freshness);
        for path in IngressPath::ALL {
            prop_assert_eq!(
                empty_gate.admit(path, &env, issued_at),
                Err(RejectReason::UnknownSigner)
            );
        }
        prop_assert_eq!(empty_gate.admitted_count(), 0);

        // Authorized gate admits once on first_path, then rejects replay on any path.
        let mut gate = IngestGate::new(vec![make_auth(&sk, "node-a", &["sync/write"])], freshness);
        prop_assert_eq!(gate.signer_count(), 1);
        let admitted = gate
            .admit(first_path, &env, issued_at)
            .map_err(|err| TestCaseError::fail(format!("expected admission: {err:?}")))?;
        prop_assert_eq!(
            admitted,
            Admission {
                signer: "node-a".to_owned(),
                scope: "sync/write".to_owned(),
                event_id,
                path: first_path,
            }
        );
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&digest));

        let replay_res = gate.admit(replay_path, &env, issued_at);
        prop_assert_eq!(replay_res, Err(RejectReason::Replay));
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&digest));
    }

    #[test]
    fn six_stage_rejection_precedence_preserves_gate_state(
        signer_seed in any::<[u8; 32]>(),
        unknown_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        issued_at in 500_u64..=10_000_u64,
        max_age in 10_u64..=200_u64,
        max_future_skew in 0_u64..=50_u64,
        path in arb_ingress_path(),
    ) {
        let sk = SigningKey::from_bytes(&signer_seed);
        let unknown_sk = SigningKey::from_bytes(&unknown_seed);
        prop_assume!(sk.verifying_key().to_bytes() != unknown_sk.verifying_key().to_bytes());

        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut gate = IngestGate::new(vec![make_auth(&sk, "node-a", &["scope/ok"])], freshness);
        let valid_env = sign_envelope(&sk, "node-a", "scope/ok", &payload, event_id, issued_at);

        // Stage 1: Unsigned takes precedence even over UnknownSigner.
        let mut unsigned_unknown = sign_envelope(&unknown_sk, "rogue", "scope/ok", &payload, event_id, issued_at);
        unsigned_unknown.signature = None;
        prop_assert_eq!(
            gate.admit(path, &unsigned_unknown, issued_at),
            Err(RejectReason::Unsigned)
        );

        // Stage 2a: UnknownSigner.
        let unknown_env = sign_envelope(&unknown_sk, "node-a", "scope/ok", &payload, event_id, issued_at);
        prop_assert_eq!(
            gate.admit(path, &unknown_env, issued_at),
            Err(RejectReason::UnknownSigner)
        );

        // Stage 2b: SignerMismatch (checked before signature validity).
        let mut mismatch_env = sign_envelope(&sk, "node-impostor", "scope/ok", &payload, event_id, issued_at);
        mismatch_env.signature = Some([0xAA; ED25519_SIGNATURE_LEN]);
        prop_assert_eq!(
            gate.admit(path, &mismatch_env, issued_at),
            Err(RejectReason::SignerMismatch {
                claimed: "node-impostor".to_owned(),
                bound_to: "node-a".to_owned(),
            })
        );

        // Stage 3: InvalidSignature.
        let mut bad_sig = valid_env.clone();
        if let Some(sig) = bad_sig.signature.as_mut() {
            sig[0] ^= 0xFF;
        }
        prop_assert_eq!(
            gate.admit(path, &bad_sig, issued_at),
            Err(RejectReason::InvalidSignature)
        );

        // Stage 4: SemanticInvalid (empty payload, empty scope, or tampered payload bytes).
        let empty_payload_env = sign_envelope(&sk, "node-a", "scope/ok", &[], event_id, issued_at);
        prop_assert_eq!(
            gate.admit(path, &empty_payload_env, issued_at),
            Err(RejectReason::SemanticInvalid)
        );
        let empty_scope_env = sign_envelope(&sk, "node-a", "", &payload, event_id, issued_at);
        prop_assert_eq!(
            gate.admit(path, &empty_scope_env, issued_at),
            Err(RejectReason::SemanticInvalid)
        );
        let mut tampered_payload = valid_env.clone();
        tampered_payload.payload[0] ^= 0x01;
        prop_assert_eq!(
            gate.admit(path, &tampered_payload, issued_at),
            Err(RejectReason::SemanticInvalid)
        );

        // Stage 5: NotAuthorized.
        let unauth_env = sign_envelope(&sk, "node-a", "scope/denied", &payload, event_id, issued_at);
        prop_assert_eq!(
            gate.admit(path, &unauth_env, issued_at),
            Err(RejectReason::NotAuthorized {
                scope: "scope/denied".to_owned(),
            })
        );

        // Stage 6: FutureSkew and Stale.
        let future_now = issued_at.saturating_sub(max_future_skew + 1);
        if issued_at > future_now.saturating_add(max_future_skew) {
            let err = gate.admit(path, &valid_env, future_now);
            prop_assert_eq!(err, Err(RejectReason::FutureSkew));
            prop_assert!(RejectReason::FutureSkew.is_freshness_error());
            prop_assert!(!RejectReason::FutureSkew.is_replay());
        }
        let stale_now = issued_at + max_age + 1;
        prop_assert_eq!(
            gate.admit(path, &valid_env, stale_now),
            Err(RejectReason::Stale)
        );
        prop_assert!(RejectReason::Stale.is_freshness_error());

        // Zero state mutated after all refusals.
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), None);
    }
}

#[test]
fn b32_constants_and_reject_reason_display_are_non_empty() {
    assert_eq!(ED25519_PUBLIC_KEY_LEN, 32);
    assert_eq!(ED25519_SIGNATURE_LEN, 64);

    let reasons = [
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
    for reason in &reasons {
        assert!(!reason.to_string().is_empty());
    }
    assert!(RejectReason::Replay.is_replay());
    assert!(!RejectReason::Unsigned.is_replay());
}
