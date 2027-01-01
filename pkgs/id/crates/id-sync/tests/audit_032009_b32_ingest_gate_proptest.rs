//! Property-based invariants for `federation::slices::b32_ingest_gate`.
//!
//! Covers uniform admission across all 5 `IngressPath` variants (no local or
//! loopback bypass), `FreshnessWindow::is_within` boundary invariants,
//! replay protection (`Replay` + `admitted_digest`), and every `RejectReason`
//! path (`Unsigned`, `UnknownSigner`, `SignerMismatch`, `InvalidSignature`,
//! `SemanticInvalid`, `NotAuthorized`, `Stale`, `FutureSkew`, `Replay`).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, payload_digest,
    sign_envelope,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn universal_gate_uniform_across_all_ingress_paths_and_replay_idempotent(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        // The gate's semantic validation refuses empty payloads, so the
        // universally-admitted envelope carries at least one byte.
        payload in prop::collection::vec(any::<u8>(), 1..128),
        now in 500u64..100_000,
        max_age in 10u64..300,
        max_future_skew in 10u64..100,
        path_idx in 0usize..5usize,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let signer = "peer-alpha";
        let scope = "scope-main";

        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        prop_assert!(freshness.is_within(now, now));
        prop_assert!(freshness.is_within(now.saturating_sub(max_age), now));
        prop_assert!(!freshness.is_within(now.saturating_sub(max_age).saturating_sub(1), now));
        prop_assert!(freshness.is_within(now.saturating_add(max_future_skew), now));
        prop_assert!(!freshness.is_within(now.saturating_add(max_future_skew).saturating_add(1), now));

        let mut scopes = BTreeSet::new();
        scopes.insert(scope.to_owned());
        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: signer.to_owned(),
                verifying_key: vk,
                scopes,
            }],
            freshness,
        );
        prop_assert_eq!(gate.signer_count(), 1);
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert_eq!(gate.freshness(), freshness);

        let path = IngressPath::ALL[path_idx];
        let env = sign_envelope(&sk, signer, scope, &payload, event_id, now);
        let adm = gate.admit(path, &env, now);
        prop_assert!(adm.is_ok());
        if let Ok(a) = adm {
            prop_assert_eq!(a.signer, signer);
            prop_assert_eq!(a.scope, scope);
            prop_assert_eq!(a.event_id, event_id);
            prop_assert_eq!(a.path, path);
        }
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&payload_digest(&payload)));

        // Re-submitting on ANY ingress path (including Local) is rejected as Replay.
        for other_path in IngressPath::ALL {
            let replay = gate.admit(other_path, &env, now);
            prop_assert_eq!(replay, Err(RejectReason::Replay));
        }
    }

    #[test]
    fn universal_gate_rejects_every_failure_mode_even_on_local_path(
        seed_good in any::<[u8; 32]>(),
        seed_other in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        now in 1_000u64..50_000,
    ) {
        let sk_good = SigningKey::from_bytes(&seed_good);
        let sk_other = SigningKey::from_bytes(&seed_other);
        let vk_good = sk_good.verifying_key().to_bytes();
        let vk_other = sk_other.verifying_key().to_bytes();
        prop_assume!(vk_good != vk_other);

        let mut scopes = BTreeSet::new();
        scopes.insert("scope-ok".to_owned());
        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "alice".to_owned(),
                verifying_key: vk_good,
                scopes,
            }],
            FreshnessWindow {
                max_age: 100,
                max_future_skew: 50,
            },
        );

        let base = sign_envelope(&sk_good, "alice", "scope-ok", &payload, event_id, now);

        // 1. Unsigned
        let mut unsigned = base.clone();
        unsigned.signature = None;
        prop_assert_eq!(
            gate.admit(IngressPath::Local, &unsigned, now),
            Err(RejectReason::Unsigned)
        );

        // 2. UnknownSigner
        let unknown = sign_envelope(&sk_other, "mallory", "scope-ok", &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(IngressPath::Local, &unknown, now),
            Err(RejectReason::UnknownSigner)
        );

        // 3. SignerMismatch (valid key bound to alice, claiming bob)
        let mismatch = sign_envelope(&sk_good, "bob", "scope-ok", &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(IngressPath::Local, &mismatch, now),
            Err(RejectReason::SignerMismatch {
                claimed: "bob".to_owned(),
                bound_to: "alice".to_owned(),
            })
        );

        // 4. InvalidSignature
        let mut bad_sig = base.clone();
        if let Some(ref mut s) = bad_sig.signature {
            s[0] ^= 0xFF;
        }
        prop_assert_eq!(
            gate.admit(IngressPath::Local, &bad_sig, now),
            Err(RejectReason::InvalidSignature)
        );

        // 5. SemanticInvalid (payload_digest disagrees with payload, re-signed)
        let mut bad_digest = base.clone();
        bad_digest.payload_digest[0] ^= 0xFF;
        let sig = ed25519_dalek::Signer::sign(&sk_good, &bad_digest.preimage()).to_bytes();
        bad_digest.signature = Some(sig);
        prop_assert_eq!(
            gate.admit(IngressPath::Local, &bad_digest, now),
            Err(RejectReason::SemanticInvalid)
        );

        // 6. NotAuthorized (scope not granted)
        let wrong_scope = sign_envelope(&sk_good, "alice", "scope-denied", &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(IngressPath::Local, &wrong_scope, now),
            Err(RejectReason::NotAuthorized {
                scope: "scope-denied".to_owned(),
            })
        );

        // 7. Stale
        let stale = sign_envelope(&sk_good, "alice", "scope-ok", &payload, event_id, now.saturating_sub(101));
        prop_assert_eq!(
            gate.admit(IngressPath::Local, &stale, now),
            Err(RejectReason::Stale)
        );

        // 8. FutureSkew
        let future = sign_envelope(&sk_good, "alice", "scope-ok", &payload, event_id, now.saturating_add(51));
        prop_assert_eq!(
            gate.admit(IngressPath::Local, &future, now),
            Err(RejectReason::FutureSkew)
        );

        // None of the rejected envelopes were admitted.
        prop_assert_eq!(gate.admitted_count(), 0);
    }
}

#[test]
fn ingress_path_labels_and_reject_reason_helpers() {
    let names: Vec<&str> = IngressPath::ALL.iter().map(|p| p.as_str()).collect();
    assert_eq!(
        names,
        vec!["local", "loopback", "internal", "hosted", "remote"]
    );

    assert!(RejectReason::Replay.is_replay());
    assert!(!RejectReason::Stale.is_replay());
    assert!(RejectReason::Stale.is_freshness_error());
    assert!(RejectReason::FutureSkew.is_freshness_error());
    assert!(!RejectReason::Unsigned.is_freshness_error());
}
