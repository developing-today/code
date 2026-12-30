//! Property-based invariants for `federation::slices::b06_rejection_events`.
//!
//! Covers policy digest order invariance, hash-chained `RejectionLog` integrity,
//! `Visibility::LocalOnly`, `RejectionExporter` lifecycle, tamper detection via
//! `verify_chain`, valid-admission vs replay classification, and snapshot
//! counter consistency.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b06_rejection_events::{
    ChainError, GENESIS, KeyStatus, ObservedGate, REASON_CLASSES, RejectionEvent,
    RejectionExporter, RejectionLog, Visibility, policy_digest, reason_class, verify_chain,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, FreshnessWindow, IngressPath, RejectReason, SignerAuthorization, payload_digest,
    sign_envelope,
};
use proptest::prelude::*;

struct RecordingExporter {
    events: Arc<Mutex<Vec<RejectionEvent>>>,
}

impl RejectionExporter for RecordingExporter {
    fn export(&mut self, event: &RejectionEvent) {
        if let Ok(mut guard) = self.events.lock() {
            guard.push(event.clone());
        }
    }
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

fn arb_scope() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("world/alpha".to_owned()),
        Just("world/beta".to_owned()),
        Just("world/gamma".to_owned()),
    ]
}

fn auth_for(seed: [u8; 32], identity: &str, scopes: &[&str]) -> (SigningKey, SignerAuthorization) {
    let signing_key = SigningKey::from_bytes(&seed);
    let scope_set: BTreeSet<String> = scopes.iter().map(|s| (*s).to_owned()).collect();
    let auth = SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: signing_key.verifying_key().to_bytes(),
        scopes: scope_set,
    };
    (signing_key, auth)
}

proptest! {
    #[test]
    fn policy_digest_is_order_invariant_and_freshness_sensitive(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        max_age in 1u64..10_000,
        max_skew in 0u64..1_000,
    ) {
        let (_, auth_a) = auth_for(seed_a, "alice", &["world/alpha", "world/beta"]);
        let (_, auth_b) = auth_for(seed_b, "bob", &["world/gamma"]);
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew: max_skew,
        };

        let digest_ab = policy_digest(&[auth_a.clone(), auth_b.clone()], freshness);
        let digest_ba = policy_digest(&[auth_b, auth_a.clone()], freshness);
        prop_assert_eq!(digest_ab, digest_ba);

        let alt_freshness = FreshnessWindow {
            max_age: max_age.saturating_add(1),
            max_future_skew: max_skew,
        };
        let digest_alt = policy_digest(&[auth_a], alt_freshness);
        prop_assert_ne!(digest_ab, digest_alt);
    }

    #[test]
    fn unsigned_rejections_preserve_chain_counts_and_snapshot(
        seed in any::<[u8; 32]>(),
        batches in prop::collection::vec(
            (arb_path(), arb_scope(), any::<[u8; 32]>(), prop::collection::vec(any::<u8>(), 0..64), 100u64..10_000),
            1..12,
        ),
    ) {
        let (_, auth) = auth_for(seed, "alice", &["world/alpha", "world/beta"]);
        let freshness = FreshnessWindow {
            max_age: 600,
            max_future_skew: 60,
        };
        let mut gate = ObservedGate::new(vec![auth], freshness);
        let expected_policy = gate.policy_digest();

        for (path, scope, event_id, payload, now) in &batches {
            let env = Envelope {
                signer: "alice".to_owned(),
                verifying_key: [0xAB; 32],
                signature: None,
                scope: scope.clone(),
                payload: payload.clone(),
                payload_digest: payload_digest(payload),
                event_id: *event_id,
                issued_at: *now,
            };
            let result = gate.admit(*path, &env, *now);
            prop_assert_eq!(result, Err(RejectReason::Unsigned));
        }

        let batch_len_u64 = u64::try_from(batches.len()).unwrap_or(u64::MAX);
        let log = gate.log();
        prop_assert_eq!(log.len(), batches.len());
        prop_assert!(!log.is_empty());
        prop_assert_eq!(log.verify_chain(), Ok(()));

        for (idx, event) in log.events().iter().enumerate() {
            let idx_u64 = u64::try_from(idx).unwrap_or(u64::MAX);
            prop_assert_eq!(event.sequence, idx_u64);
            prop_assert_eq!(event.visibility, Visibility::LocalOnly);
            prop_assert_eq!(event.policy_digest, expected_policy);
            prop_assert!(!event.signed);
            prop_assert_eq!(event.class(), "unsigned");
            prop_assert!(!event.record_bytes().is_empty());
        }

        let counts = log.counts();
        prop_assert_eq!(counts.len(), REASON_CLASSES.len());
        let total_by_class: u64 = counts.values().copied().sum();
        prop_assert_eq!(total_by_class, batch_len_u64);

        let total_by_path: u64 = log.counts_by_path().values().copied().sum();
        prop_assert_eq!(total_by_path, batch_len_u64);

        let total_by_scope: u64 = log.counts_by_scope().values().copied().sum();
        prop_assert_eq!(total_by_scope, batch_len_u64);

        let snap = gate.snapshot();
        prop_assert_eq!(snap.total_rejections, batches.len());
        prop_assert_eq!(snap.unsigned_rejections, batches.len());
        prop_assert_eq!(snap.digest_mismatch_rejections, 0);
        prop_assert_eq!(snap.head_digest, log.head());
        prop_assert_eq!(log.events_since(0).len(), batches.len());
        prop_assert!(log.events_since(batch_len_u64).is_empty());
    }

    #[test]
    fn valid_admission_then_replay_records_single_bound_replay(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        // The gate's semantic validation refuses empty payloads, so the
        // validly-admitted envelope carries at least one byte.
        payload in prop::collection::vec(any::<u8>(), 1..128),
        path in arb_path(),
        now in 1_000u64..100_000,
    ) {
        let (signing_key, auth) = auth_for(seed, "alice", &["world/alpha"]);
        let freshness = FreshnessWindow {
            max_age: 600,
            max_future_skew: 60,
        };
        let mut gate = ObservedGate::new(vec![auth], freshness);
        let env = sign_envelope(&signing_key, "alice", "world/alpha", &payload, event_id, now);

        let first = gate.admit(path, &env, now);
        prop_assert!(first.is_ok());
        prop_assert!(gate.log().is_empty());
        prop_assert_eq!(gate.gate().admitted_count(), 1);

        let second = gate.admit(path, &env, now);
        prop_assert_eq!(second, Err(RejectReason::Replay));
        prop_assert_eq!(gate.log().len(), 1);
        prop_assert_eq!(gate.log().verify_chain(), Ok(()));

        if let Some(ev) = gate.log().events().first() {
            prop_assert_eq!(ev.class(), "replay");
            prop_assert!(ev.signed);
            prop_assert_eq!(&ev.key_status, &KeyStatus::BoundTo("alice".to_owned()));
            prop_assert_eq!(ev.prev, GENESIS);
        } else {
            prop_assert!(false, "expected one recorded replay event");
        }
    }

    #[test]
    fn verify_chain_detects_sequence_and_link_tampering(
        seed in any::<[u8; 32]>(),
        ev_a in any::<[u8; 32]>(),
        ev_b in any::<[u8; 32]>(),
        now in 100u64..10_000,
    ) {
        let (_, auth) = auth_for(seed, "alice", &["world/alpha"]);
        let freshness = FreshnessWindow {
            max_age: 600,
            max_future_skew: 60,
        };
        let mut gate = ObservedGate::new(vec![auth], freshness);

        for event_id in [ev_a, ev_b] {
            let env = Envelope {
                signer: "alice".to_owned(),
                verifying_key: [0x11; 32],
                signature: None,
                scope: "world/alpha".to_owned(),
                payload: vec![1, 2, 3],
                payload_digest: payload_digest(&[1, 2, 3]),
                event_id,
                issued_at: now,
            };
            let _ = gate.admit(IngressPath::Remote, &env, now);
        }

        let mut bad_seq = gate.log().events().to_vec();
        bad_seq[1].sequence = 99;
        prop_assert_eq!(verify_chain(&bad_seq), Err(ChainError::Sequence(1)));

        let mut bad_link = gate.log().events().to_vec();
        bad_link[1].prev[0] ^= 0xFF;
        prop_assert_eq!(verify_chain(&bad_link), Err(ChainError::Link(1)));

        let mut mutated_first = gate.log().events().to_vec();
        mutated_first[0].claimed_signer.push_str("-tampered");
        prop_assert_eq!(verify_chain(&mutated_first), Err(ChainError::Link(1)));
    }
}

#[test]
fn exporter_mirrors_while_enabled_and_stops_when_disabled() {
    let (_, auth) = auth_for([7u8; 32], "alice", &["world/alpha"]);
    let freshness = FreshnessWindow {
        max_age: 600,
        max_future_skew: 60,
    };
    let mut gate = ObservedGate::new(vec![auth], freshness);
    assert!(!gate.export_enabled());

    let sink = Arc::new(Mutex::new(Vec::new()));
    gate.enable_export(Box::new(RecordingExporter {
        events: Arc::clone(&sink),
    }));
    assert!(gate.export_enabled());

    let env1 = Envelope {
        signer: "alice".to_owned(),
        verifying_key: [0x22; 32],
        signature: None,
        scope: "world/alpha".to_owned(),
        payload: b"one".to_vec(),
        payload_digest: payload_digest(b"one"),
        event_id: [1u8; 32],
        issued_at: 500,
    };
    let _ = gate.admit(IngressPath::Hosted, &env1, 500);

    let disabled = gate.disable_export();
    assert!(disabled.is_some());
    assert!(!gate.export_enabled());

    let env2 = Envelope {
        event_id: [2u8; 32],
        ..env1
    };
    let _ = gate.admit(IngressPath::Hosted, &env2, 501);

    assert_eq!(gate.log().len(), 2);
    if let Ok(guard) = sink.lock() {
        assert_eq!(guard.len(), 1);
        assert_eq!(guard[0].event_id, [1u8; 32]);
    }
}

#[test]
fn empty_log_and_reason_classes_boundary_invariants() {
    let empty = RejectionLog::default();
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
    assert_eq!(empty.head(), GENESIS);
    assert_eq!(empty.verify_chain(), Ok(()));
    assert_eq!(empty.snapshot().total_rejections, 0);
    assert_eq!(empty.snapshot().first_observed_at, None);
    assert_eq!(empty.snapshot().last_observed_at, None);

    let unique: BTreeSet<&str> = REASON_CLASSES.iter().copied().collect();
    assert_eq!(unique.len(), 9);
    assert_eq!(reason_class(&RejectReason::Unsigned), "unsigned");
    assert_eq!(reason_class(&RejectReason::Replay), "replay");
    assert_eq!(reason_class(&RejectReason::Stale), "stale");
    assert_eq!(reason_class(&RejectReason::FutureSkew), "future_skew");
}
