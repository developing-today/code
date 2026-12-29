//! Property-based tests for `id_sync::federation::slices::b06_rejection_events`:
//! `ObservedGate` hash-chained local rejection logging, counter and snapshot
//! conservation, `verify_chain` tamper detection, `RejectionExporter` toggle
//! behavior, and order-independent `policy_digest`.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b06_rejection_events::{
    ChainError, GENESIS, ObservedGate, REASON_CLASSES, RejectionEvent, RejectionExporter,
    Visibility, policy_digest, verify_chain,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngressPath, RejectReason, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

struct VecExporter {
    sink: Arc<Mutex<Vec<RejectionEvent>>>,
}

impl RejectionExporter for VecExporter {
    fn export(&mut self, event: &RejectionEvent) {
        if let Ok(mut guard) = self.sink.lock() {
            guard.push(event.clone());
        }
    }
}

fn ingress_path(idx: u8) -> IngressPath {
    match idx % 5 {
        0 => IngressPath::Local,
        1 => IngressPath::Loopback,
        2 => IngressPath::Internal,
        3 => IngressPath::Hosted,
        _ => IngressPath::Remote,
    }
}

fn make_auth(seed: u8, identity: &str, scope: &str) -> (SigningKey, SignerAuthorization) {
    let sk = SigningKey::from_bytes(&[seed; 32]);
    let mut scopes = BTreeSet::new();
    scopes.insert(scope.to_owned());
    let auth = SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: sk.verifying_key().to_bytes(),
        scopes,
    };
    (sk, auth)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn observed_gate_chains_rejections_and_conserves_all_counters(
        seed in 1_u8..=240_u8,
        cases in prop::collection::vec((0_u8..5_u8, 0_u8..5_u8), 1..=16),
    ) {
        prop_assert_eq!(REASON_CLASSES.len(), 9);
        let (alice_sk, alice_auth) = make_auth(seed, "alice", "room/alpha");
        let unknown_sk = SigningKey::from_bytes(&[seed.wrapping_add(11); 32]);
        let freshness = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut gate = ObservedGate::new(vec![alice_auth], freshness);
        prop_assert!(gate.log().is_empty());
        prop_assert_eq!(gate.log().head(), GENESIS);

        let now = 1_000_u64;
        for (idx, (path_tag, fault_kind)) in cases.iter().copied().enumerate() {
            let path = ingress_path(path_tag);
            let event_id = [u8::try_from(idx.saturating_add(1)).unwrap_or(1); 32];
            let mut env = match fault_kind {
                0 => {
                    let mut e = sign_envelope(&alice_sk, "alice", "room/alpha", b"hi", event_id, now);
                    e.signature = None;
                    e
                }
                1 => sign_envelope(&unknown_sk, "mallory", "room/alpha", b"hi", event_id, now),
                2 => {
                    let mut e = sign_envelope(&alice_sk, "alice", "room/alpha", b"hi", event_id, now);
                    if let Some(sig) = e.signature.as_mut() {
                        sig[0] ^= 0xFF;
                    }
                    e
                }
                3 => sign_envelope(&alice_sk, "alice", "room/alpha", b"hi", event_id, now.saturating_sub(100)),
                _ => sign_envelope(&alice_sk, "alice", "room/beta", b"hi", event_id, now),
            };
            // Ensure deterministic non-empty payload
            if env.payload.is_empty() {
                env.payload.push(1);
            }
            let res = gate.admit(path, &env, now.saturating_add(u64::try_from(idx).unwrap_or(0)));
            prop_assert!(res.is_err());
        }

        let log = gate.log();
        prop_assert_eq!(log.len(), cases.len());
        prop_assert_eq!(log.verify_chain(), Ok(()));
        for event in log.events() {
            prop_assert_eq!(event.visibility, Visibility::LocalOnly);
            prop_assert_eq!(event.policy_digest, gate.policy_digest());
        }

        let class_sum: u64 = log.counts().values().copied().sum();
        let path_sum: u64 = log.counts_by_path().values().copied().sum();
        let scope_sum: u64 = log.counts_by_scope().values().copied().sum();
        let expected_len_u64 = u64::try_from(cases.len()).unwrap_or(u64::MAX);
        prop_assert_eq!(class_sum, expected_len_u64);
        prop_assert_eq!(path_sum, expected_len_u64);
        prop_assert_eq!(scope_sum, expected_len_u64);

        let mid = u64::try_from(cases.len() / 2).unwrap_or(0);
        prop_assert_eq!(log.events_since(mid).len(), cases.len().saturating_sub(cases.len() / 2));

        let snap = gate.snapshot();
        prop_assert_eq!(snap.total_rejections, cases.len());
        prop_assert_eq!(snap.head_digest, log.head());
        prop_assert_eq!(snap.counts_by_class, log.counts());
    }

    #[test]
    fn verify_chain_detects_sequence_and_link_tampering(
        seed in 1_u8..=240_u8,
        count in 2_usize..=8_usize,
        tamper_idx_raw in 0_usize..=16_usize,
    ) {
        let (alice_sk, alice_auth) = make_auth(seed, "alice", "room/alpha");
        let freshness = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut gate = ObservedGate::new(vec![alice_auth], freshness);
        for i in 0..count {
            let mut env = sign_envelope(
                &alice_sk,
                "alice",
                "room/alpha",
                b"payload",
                [u8::try_from(i.saturating_add(1)).unwrap_or(1); 32],
                1_000,
            );
            env.signature = None;
            prop_assert_eq!(
                gate.admit(IngressPath::Remote, &env, 1_000),
                Err(RejectReason::Unsigned)
            );
        }

        let pos = tamper_idx_raw % count;
        let mut seq_tampered = gate.log().events().to_vec();
        if let Some(ev) = seq_tampered.get_mut(pos) {
            ev.sequence = ev.sequence.saturating_add(1);
        }
        prop_assert_eq!(verify_chain(&seq_tampered), Err(ChainError::Sequence(pos)));

        let mut link_tampered = gate.log().events().to_vec();
        if let Some(ev) = link_tampered.get_mut(pos) {
            ev.prev[0] ^= 0x01;
        }
        prop_assert_eq!(verify_chain(&link_tampered), Err(ChainError::Link(pos)));
    }

    #[test]
    fn exporter_receives_events_only_while_enabled(
        seed in 1_u8..=240_u8,
        n_before in 1_usize..=4_usize,
        n_during in 1_usize..=4_usize,
        n_after in 1_usize..=4_usize,
    ) {
        let (alice_sk, alice_auth) = make_auth(seed, "alice", "room/alpha");
        let freshness = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut gate = ObservedGate::new(vec![alice_auth], freshness);
        prop_assert!(!gate.export_enabled());

        let sink = Arc::new(Mutex::new(Vec::new()));
        let mut id_counter = 1_u8;

        for _ in 0..n_before {
            let mut env = sign_envelope(&alice_sk, "alice", "room/alpha", b"x", [id_counter; 32], 500);
            id_counter = id_counter.wrapping_add(1);
            env.signature = None;
            let _ = gate.admit(IngressPath::Local, &env, 500);
        }

        gate.enable_export(Box::new(VecExporter {
            sink: Arc::clone(&sink),
        }));
        prop_assert!(gate.export_enabled());

        for _ in 0..n_during {
            let mut env = sign_envelope(&alice_sk, "alice", "room/alpha", b"x", [id_counter; 32], 500);
            id_counter = id_counter.wrapping_add(1);
            env.signature = None;
            let _ = gate.admit(IngressPath::Local, &env, 500);
        }

        let removed = gate.disable_export();
        prop_assert!(removed.is_some());
        prop_assert!(!gate.export_enabled());

        for _ in 0..n_after {
            let mut env = sign_envelope(&alice_sk, "alice", "room/alpha", b"x", [id_counter; 32], 500);
            id_counter = id_counter.wrapping_add(1);
            env.signature = None;
            let _ = gate.admit(IngressPath::Local, &env, 500);
        }

        prop_assert_eq!(gate.log().len(), n_before + n_during + n_after);
        if let Ok(exported) = sink.lock() {
            prop_assert_eq!(exported.len(), n_during);
        } else {
            return Err(TestCaseError::fail("exporter mutex poisoned"));
        }
    }

    #[test]
    fn policy_digest_is_order_independent_over_signers(
        seed_a in 1_u8..=120_u8,
        seed_b in 121_u8..=240_u8,
        max_age in 1_u64..=10_000_u64,
        max_skew in 0_u64..=1_000_u64,
    ) {
        let (_, auth_a) = make_auth(seed_a, "alice", "scope/a");
        let (_, auth_b) = make_auth(seed_b, "bob", "scope/b");
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew: max_skew,
        };
        let other_freshness = FreshnessWindow {
            max_age: max_age.saturating_add(1),
            max_future_skew: max_skew,
        };

        let d1 = policy_digest(&[auth_a.clone(), auth_b.clone()], freshness);
        let d2 = policy_digest(&[auth_b, auth_a.clone()], freshness);
        let d3 = policy_digest(&[auth_a], other_freshness);
        prop_assert_eq!(d1, d2);
        prop_assert_ne!(d1, d3);
    }
}
