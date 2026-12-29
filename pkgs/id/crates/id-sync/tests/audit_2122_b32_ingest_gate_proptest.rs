//! Property-based and boundary tests for `federation::slices::b32_ingest_gate`.
//!
//! Verifies universal ingress path parity, fail-closed signature/binding/
//! semantic/authorization/freshness/replay rejection precedence, digest
//! sensitivity, and `FreshnessWindow` boundary saturation.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    EventId, FreshnessWindow, IngestGate, IngressPath, LogicalTime, RejectReason,
    SignerAuthorization, payload_digest, sign_envelope,
};
use proptest::prelude::*;

fn path_strategy() -> impl Strategy<Value = IngressPath> {
    prop::sample::select(IngressPath::ALL.to_vec())
}

fn non_empty_payload_strategy() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..128)
}

fn scope_strategy() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "sync:write".to_owned(),
        "sync:read".to_owned(),
        "fed:announce".to_owned(),
        "fed:gossip".to_owned(),
    ])
}

fn make_auth(sk: &SigningKey, identity: &str, scopes: &[&str]) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: sk.verifying_key().to_bytes(),
        scopes: scopes
            .iter()
            .map(|s| (*s).to_owned())
            .collect::<BTreeSet<_>>(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn payload_digest_is_deterministic_and_bit_sensitive(
        payload in non_empty_payload_strategy(),
        flip_idx_raw in any::<usize>(),
        bit_shift in 0u8..8u8,
    ) {
        let d1 = payload_digest(&payload);
        let d2 = payload_digest(&payload);
        prop_assert_eq!(d1, d2);

        let mut mutated = payload.clone();
        let idx = flip_idx_raw % mutated.len();
        mutated[idx] ^= 1u8 << bit_shift;
        prop_assert_ne!(payload_digest(&mutated), d1);
    }

    #[test]
    fn freshness_window_boundaries_and_saturation(
        issued_at in any::<LogicalTime>(),
        max_age in any::<LogicalTime>(),
        max_future_skew in any::<LogicalTime>(),
    ) {
        let window = FreshnessWindow { max_age, max_future_skew };
        prop_assert!(window.is_within(issued_at, issued_at));
        prop_assert!(window.is_within(issued_at, issued_at.saturating_add(max_age)));

        let earliest_now = issued_at.saturating_sub(max_future_skew);
        prop_assert!(window.is_within(issued_at, earliest_now));
    }

    #[test]
    fn valid_signed_envelope_admitted_across_all_paths_and_replays_blocked(
        seed in any::<[u8; 32]>(),
        event_id in any::<EventId>(),
        payload in non_empty_payload_strategy(),
        scope in scope_strategy(),
        path_first in path_strategy(),
        path_second in path_strategy(),
        issued_at in 1_000u64..500_000u64,
        max_age in 10u64..10_000u64,
        max_future_skew in 10u64..10_000u64,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let auth = make_auth(&sk, "peer-alpha", &[scope.as_str()]);
        let window = FreshnessWindow { max_age, max_future_skew };
        let mut gate = IngestGate::new(vec![auth], window);

        prop_assert_eq!(gate.signer_count(), 1);
        prop_assert_eq!(gate.freshness(), window);
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));

        let env = sign_envelope(&sk, "peer-alpha", &scope, &payload, event_id, issued_at);
        let res = gate.admit(path_first, &env, issued_at);
        prop_assert!(res.is_ok());
        if let Ok(adm) = res {
            prop_assert_eq!(adm.signer, "peer-alpha");
            prop_assert_eq!(adm.scope, scope);
            prop_assert_eq!(adm.event_id, event_id);
            prop_assert_eq!(adm.path, path_first);
        }

        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&env.payload_digest));

        let replay = gate.admit(path_second, &env, issued_at);
        prop_assert_eq!(&replay, &Err(RejectReason::Replay));
        if let Err(err) = replay {
            prop_assert!(err.is_replay());
            prop_assert!(!err.is_freshness_error());
        }
        prop_assert_eq!(gate.admitted_count(), 1);
    }

    #[test]
    fn unsigned_unknown_mismatch_and_invalid_signature_rejected(
        seed_known in any::<[u8; 32]>(),
        seed_unknown in any::<[u8; 32]>(),
        event_id in any::<EventId>(),
        payload in non_empty_payload_strategy(),
        path in path_strategy(),
    ) {
        prop_assume!(seed_known != seed_unknown);
        let sk_known = SigningKey::from_bytes(&seed_known);
        let sk_unknown = SigningKey::from_bytes(&seed_unknown);
        let auth = make_auth(&sk_known, "bound-peer", &["sync:write"]);
        let window = FreshnessWindow { max_age: 600, max_future_skew: 60 };
        let mut gate = IngestGate::new(vec![auth], window);

        let mut unsigned = sign_envelope(&sk_known, "bound-peer", "sync:write", &payload, event_id, 1_000);
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, 1_000), Err(RejectReason::Unsigned));

        let unknown = sign_envelope(&sk_unknown, "bound-peer", "sync:write", &payload, event_id, 1_000);
        prop_assert_eq!(gate.admit(path, &unknown, 1_000), Err(RejectReason::UnknownSigner));

        let mismatch = sign_envelope(&sk_known, "impostor-peer", "sync:write", &payload, event_id, 1_000);
        prop_assert_eq!(
            gate.admit(path, &mismatch, 1_000),
            Err(RejectReason::SignerMismatch {
                claimed: "impostor-peer".to_owned(),
                bound_to: "bound-peer".to_owned(),
            })
        );

        let mut bad_sig = sign_envelope(&sk_known, "bound-peer", "sync:write", &payload, event_id, 1_000);
        if let Some(sig) = bad_sig.signature.as_mut() {
            sig[0] ^= 0xFF;
        }
        prop_assert_eq!(gate.admit(path, &bad_sig, 1_000), Err(RejectReason::InvalidSignature));
        prop_assert_eq!(gate.admitted_count(), 0);
    }

    #[test]
    fn semantic_authorization_and_freshness_rejections(
        seed in any::<[u8; 32]>(),
        event_id in any::<EventId>(),
        payload in non_empty_payload_strategy(),
        path in path_strategy(),
        now in 10_000u64..500_000u64,
        max_age in 1u64..1_000u64,
        max_future_skew in 1u64..1_000u64,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let auth = make_auth(&sk, "peer-one", &["sync:write"]);
        let window = FreshnessWindow { max_age, max_future_skew };
        let mut gate = IngestGate::new(vec![auth], window);

        let empty_payload = sign_envelope(&sk, "peer-one", "sync:write", &[], event_id, now);
        prop_assert_eq!(gate.admit(path, &empty_payload, now), Err(RejectReason::SemanticInvalid));

        let empty_scope = sign_envelope(&sk, "peer-one", "", &payload, event_id, now);
        prop_assert_eq!(gate.admit(path, &empty_scope, now), Err(RejectReason::SemanticInvalid));

        let unauthorized = sign_envelope(&sk, "peer-one", "admin:root", &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(path, &unauthorized, now),
            Err(RejectReason::NotAuthorized { scope: "admin:root".to_owned() })
        );

        let future_ts = now.saturating_add(max_future_skew).saturating_add(1);
        let future_env = sign_envelope(&sk, "peer-one", "sync:write", &payload, event_id, future_ts);
        let future_res = gate.admit(path, &future_env, now);
        prop_assert_eq!(&future_res, &Err(RejectReason::FutureSkew));
        if let Err(err) = future_res {
            prop_assert!(err.is_freshness_error());
            prop_assert!(!err.is_replay());
        }

        let stale_ts = now.saturating_sub(max_age).saturating_sub(1);
        let stale_env = sign_envelope(&sk, "peer-one", "sync:write", &payload, event_id, stale_ts);
        let stale_res = gate.admit(path, &stale_env, now);
        prop_assert_eq!(&stale_res, &Err(RejectReason::Stale));
        if let Err(err) = stale_res {
            prop_assert!(err.is_freshness_error());
            prop_assert!(!err.is_replay());
        }

        prop_assert_eq!(gate.admitted_count(), 0);
    }
}

#[test]
fn ingress_path_labels_and_reject_reason_display_are_non_empty() {
    let mut labels = BTreeSet::new();
    for path in IngressPath::ALL {
        let label = path.as_str();
        assert!(!label.is_empty());
        assert!(labels.insert(label));
    }
    assert_eq!(labels.len(), 5);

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
            scope: "x".to_owned(),
        },
        RejectReason::Stale,
        RejectReason::FutureSkew,
        RejectReason::Replay,
    ];
    for reason in reasons {
        assert!(!reason.to_string().is_empty());
    }
}
