//! Property-based audit suite for `id_sync::federation::slices::b06_rejection_events`
//! (Run 158, Refs #10247).
//!
//! Covers `policy_digest` signer-order invariance and freshness sensitivity,
//! `ObservedGate` hash-chained local rejection logging, `verify_chain` tamper detection,
//! `RejectionLog` snapshot/counts/tail invariants, outcome-neutral toggleable
//! `RejectionExporter` hooks, bound vs. unbound key tracking, and `REASON_CLASSES`
//! completeness.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b06_rejection_events::{
    ChainError, GENESIS, KeyStatus, ObservedGate, REASON_CLASSES, RecordDigest, RejectionEvent,
    RejectionExporter, Visibility, policy_digest, reason_class, verify_chain,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, FreshnessWindow, IngressPath, RejectReason, SignerAuthorization, payload_digest,
};
use proptest::prelude::*;

fn make_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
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

fn signed_envelope(
    key: &SigningKey,
    signer: &str,
    scope: &str,
    event_id: [u8; 32],
    issued_at: u64,
    payload: Vec<u8>,
) -> Envelope {
    let digest = payload_digest(&payload);
    let mut env = Envelope {
        signer: signer.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        signature: None,
        scope: scope.to_owned(),
        payload,
        payload_digest: digest,
        event_id,
        issued_at,
    };
    let sig = key.sign(&env.preimage()).to_bytes();
    env.signature = Some(sig);
    env
}

struct RecordingExporter {
    digests: Rc<RefCell<Vec<RecordDigest>>>,
}

impl RejectionExporter for RecordingExporter {
    fn export(&mut self, event: &RejectionEvent) {
        self.digests.borrow_mut().push(event.digest());
    }
}

proptest! {
    #[test]
    fn policy_digest_is_signer_order_invariant_and_sensitive_to_freshness(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        max_age in 1_u64..=10_000_u64,
        max_skew in 0_u64..=1_000_u64,
    ) {
        let mut scopes_a = BTreeSet::new();
        scopes_a.insert("scope:a".to_owned());
        let mut scopes_b = BTreeSet::new();
        scopes_b.insert("scope:b".to_owned());

        let auth_a = SignerAuthorization {
            identity: "peer-a".to_owned(),
            verifying_key: make_key(seed_a).verifying_key().to_bytes(),
            scopes: scopes_a,
        };
        let auth_b = SignerAuthorization {
            identity: "peer-b".to_owned(),
            verifying_key: make_key(seed_b).verifying_key().to_bytes(),
            scopes: scopes_b,
        };

        let freshness = FreshnessWindow {
            max_age,
            max_future_skew: max_skew,
        };
        let d1 = policy_digest(&[auth_a.clone(), auth_b.clone()], freshness);
        let d2 = policy_digest(&[auth_b, auth_a.clone()], freshness);
        prop_assert_eq!(d1, d2);

        let altered_freshness = FreshnessWindow {
            max_age: max_age + 1,
            max_future_skew: max_skew,
        };
        let d3 = policy_digest(&[auth_a], altered_freshness);
        prop_assert_ne!(d1, d3);
    }

    #[test]
    fn observed_gate_builds_verifiable_chain_and_detects_tampering(
        items in prop::collection::vec(
            (
                arb_path(),
                "[a-z]{3,8}",
                "[a-z:]{3,10}",
                any::<[u8; 32]>(),
                any::<[u8; 32]>(),
                prop::collection::vec(any::<u8>(), 1..=24),
                1_u64..=50_u64,
            ),
            2..=8,
        ),
        tamper_idx_raw in any::<usize>(),
    ) {
        let mut gate = ObservedGate::new(
            Vec::new(),
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 10,
            },
        );
        prop_assert!(gate.log().is_empty());
        prop_assert_eq!(gate.log().head(), GENESIS);
        prop_assert_eq!(gate.log().verify_chain(), Ok(()));

        let mut now = 100_u64;
        for (path, signer, scope, key_bytes, event_id, payload, step) in &items {
            now = now.saturating_add(*step);
            let env = Envelope {
                signer: signer.clone(),
                verifying_key: *key_bytes,
                signature: None,
                scope: scope.clone(),
                payload_digest: payload_digest(payload),
                payload: payload.clone(),
                event_id: *event_id,
                issued_at: now,
            };
            prop_assert_eq!(gate.admit(*path, &env, now), Err(RejectReason::Unsigned));
        }

        let n = items.len();
        prop_assert_eq!(gate.log().len(), n);
        prop_assert_ne!(gate.log().head(), GENESIS);
        prop_assert_eq!(gate.log().verify_chain(), Ok(()));

        let snap = gate.snapshot();
        prop_assert_eq!(snap.total_rejections, n);
        prop_assert_eq!(snap.unsigned_rejections, n);
        prop_assert_eq!(snap.unbound_key_rejections, n);
        prop_assert_eq!(snap.digest_mismatch_rejections, 0);
        prop_assert_eq!(snap.head_digest, gate.log().head());
        prop_assert_eq!(snap.counts_by_class.values().sum::<u64>(), n as u64);
        prop_assert_eq!(gate.log().counts_by_path().values().sum::<u64>(), n as u64);
        prop_assert_eq!(gate.log().counts_by_scope().values().sum::<u64>(), n as u64);

        for k in 0..=n + 1 {
            prop_assert_eq!(gate.log().events_since(k as u64).len(), n.saturating_sub(k));
        }
        for ev in gate.log().events() {
            prop_assert_eq!(ev.visibility, Visibility::LocalOnly);
            prop_assert_eq!(ev.policy_digest, gate.policy_digest());
        }

        // Tampering with sequence number breaks ChainError::Sequence(idx).
        let idx = tamper_idx_raw % n;
        let mut bad_seq = gate.log().events().to_vec();
        bad_seq[idx].sequence = bad_seq[idx].sequence.wrapping_add(1);
        prop_assert_eq!(verify_chain(&bad_seq), Err(ChainError::Sequence(idx)));

        // Tampering with prev digest breaks ChainError::Link(idx).
        let mut bad_prev = gate.log().events().to_vec();
        bad_prev[idx].prev[0] ^= 0xFF;
        prop_assert_eq!(verify_chain(&bad_prev), Err(ChainError::Link(idx)));

        // Tampering with an earlier event's scope breaks the subsequent event's Link.
        let mut bad_body = gate.log().events().to_vec();
        bad_body[0].scope.push_str(":tampered");
        prop_assert_eq!(verify_chain(&bad_body), Err(ChainError::Link(1)));
    }

    #[test]
    fn observed_gate_exporter_and_bound_signer_admission_invariants(
        seed in any::<[u8; 32]>(),
        event_ok in any::<[u8; 32]>(),
        event_unauth in any::<[u8; 32]>(),
        path in arb_path(),
        payload in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        prop_assume!(event_ok != event_unauth);
        let key = make_key(seed);
        let vk = key.verifying_key().to_bytes();
        let mut scopes = BTreeSet::new();
        scopes.insert("scope:allowed".to_owned());

        let mut gate = ObservedGate::new(
            vec![SignerAuthorization {
                identity: "peer-bound".to_owned(),
                verifying_key: vk,
                scopes,
            }],
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 10,
            },
        );
        prop_assert!(!gate.export_enabled());

        let exported = Rc::new(RefCell::new(Vec::new()));
        gate.enable_export(Box::new(RecordingExporter {
            digests: Rc::clone(&exported),
        }));
        prop_assert!(gate.export_enabled());

        // Valid signed envelope is admitted and produces zero rejection events.
        let valid_env = signed_envelope(&key, "peer-bound", "scope:allowed", event_ok, 100, payload.clone());
        prop_assert!(gate.admit(path, &valid_env, 100).is_ok());
        prop_assert!(gate.log().is_empty());
        prop_assert!(exported.borrow().is_empty());

        // Replaying the same envelope is refused as Replay, logged, and exported.
        prop_assert_eq!(gate.admit(path, &valid_env, 101), Err(RejectReason::Replay));
        prop_assert_eq!(gate.log().len(), 1);
        prop_assert_eq!(exported.borrow().len(), 1);
        prop_assert_eq!(gate.log().events()[0].class(), "replay");
        prop_assert_eq!(
            &gate.log().events()[0].key_status,
            &KeyStatus::BoundTo("peer-bound".to_owned())
        );
        prop_assert!(gate.log().events()[0].signed);

        // Disabling export keeps fail-closed rejection and local logging intact.
        let removed = gate.disable_export();
        prop_assert!(removed.is_some());
        prop_assert!(!gate.export_enabled());

        let unauth_env = signed_envelope(&key, "peer-bound", "scope:denied", event_unauth, 102, payload);
        prop_assert_eq!(
            gate.admit(path, &unauth_env, 102),
            Err(RejectReason::NotAuthorized {
                scope: "scope:denied".to_owned(),
            })
        );
        prop_assert_eq!(gate.log().len(), 2);
        prop_assert_eq!(exported.borrow().len(), 1);
        prop_assert_eq!(gate.log().events()[1].class(), "not_authorized");
        prop_assert_eq!(gate.log().verify_chain(), Ok(()));
    }
}

#[test]
fn b06_reason_classes_cover_all_variants_uniquely() {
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
    let classes: Vec<&str> = reasons.iter().map(reason_class).collect();
    assert_eq!(classes.as_slice(), &REASON_CLASSES);
    let unique: HashSet<&str> = classes.into_iter().collect();
    assert_eq!(unique.len(), REASON_CLASSES.len());
}
