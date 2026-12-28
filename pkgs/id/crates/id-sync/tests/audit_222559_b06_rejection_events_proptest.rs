//! Property-based tests for `b06_rejection_events` (slice B06, Refs #10247).
//!
//! Covers outcome-neutral lockstep parity with bare B32 `IngestGate`,
//! hash-chain integrity and tamper detection, `RejectionLog::snapshot` and
//! `events_since` boundary invariants, `policy_digest` order-invariance,
//! and optional `RejectionExporter` enable/disable isolation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
mod b32_ingest_gate;

#[path = "../src/federation/slices/b06_rejection_events.rs"]
mod b06_rejection_events;

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use b06_rejection_events::{
    ChainError, GENESIS, KeyStatus, ObservedGate, REASON_CLASSES, RejectionEvent,
    RejectionExporter, Visibility, policy_digest, verify_chain,
};
use b32_ingest_gate::{
    Envelope, FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

const BASE_NOW: u64 = 10_000;
const FRESHNESS: FreshnessWindow = FreshnessWindow {
    max_age: 600,
    max_future_skew: 30,
};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn signer(identity: &str, seed: u8, scopes: &[&str]) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: key(seed).verifying_key().to_bytes(),
        scopes: scopes
            .iter()
            .map(|s| (*s).to_owned())
            .collect::<BTreeSet<_>>(),
    }
}

fn default_signers() -> Vec<SignerAuthorization> {
    vec![
        signer("alice", 7, &["sync", "query"]),
        signer("bob", 9, &["sync"]),
    ]
}

#[derive(Debug, Clone, Copy)]
enum CaseKind {
    ValidAlice,
    ValidBob,
    Unsigned,
    UnknownKey,
    SignerMismatch,
    BadSig,
    TamperedPayload,
    Unauthorized,
    Stale,
    FutureSkew,
}

fn case_strategy() -> impl Strategy<Value = (usize, CaseKind, u8)> {
    (
        0usize..IngressPath::ALL.len(),
        prop_oneof![
            Just(CaseKind::ValidAlice),
            Just(CaseKind::ValidBob),
            Just(CaseKind::Unsigned),
            Just(CaseKind::UnknownKey),
            Just(CaseKind::SignerMismatch),
            Just(CaseKind::BadSig),
            Just(CaseKind::TamperedPayload),
            Just(CaseKind::Unauthorized),
            Just(CaseKind::Stale),
            Just(CaseKind::FutureSkew),
        ],
        0u8..12u8,
    )
}

fn make_envelope(kind: CaseKind, id: u8) -> Envelope {
    let event_id = [id; 32];
    let payload = [b'x', id];
    match kind {
        CaseKind::ValidAlice => {
            sign_envelope(&key(7), "alice", "sync", &payload, event_id, BASE_NOW)
        }
        CaseKind::ValidBob => sign_envelope(&key(9), "bob", "sync", &payload, event_id, BASE_NOW),
        CaseKind::Unsigned => {
            let mut env = sign_envelope(&key(7), "alice", "sync", &payload, event_id, BASE_NOW);
            env.signature = None;
            env
        }
        CaseKind::UnknownKey => {
            sign_envelope(&key(11), "carol", "sync", &payload, event_id, BASE_NOW)
        }
        CaseKind::SignerMismatch => {
            sign_envelope(&key(9), "alice", "sync", &payload, event_id, BASE_NOW)
        }
        CaseKind::BadSig => {
            let mut env = sign_envelope(&key(7), "alice", "sync", &payload, event_id, BASE_NOW);
            if let Some(ref mut sig) = env.signature {
                sig[0] ^= 0xff;
            }
            env
        }
        CaseKind::TamperedPayload => {
            let mut env = sign_envelope(&key(7), "alice", "sync", &payload, event_id, BASE_NOW);
            env.payload = b"mutated".to_vec();
            env
        }
        CaseKind::Unauthorized => {
            sign_envelope(&key(9), "bob", "query", &payload, event_id, BASE_NOW)
        }
        CaseKind::Stale => {
            sign_envelope(&key(7), "alice", "sync", &payload, event_id, BASE_NOW - 601)
        }
        CaseKind::FutureSkew => {
            sign_envelope(&key(7), "alice", "sync", &payload, event_id, BASE_NOW + 31)
        }
    }
}

struct VecExporter {
    seen: Rc<RefCell<Vec<RejectionEvent>>>,
}

impl RejectionExporter for VecExporter {
    fn export(&mut self, event: &RejectionEvent) {
        self.seen.borrow_mut().push(event.clone());
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn prop_observed_gate_lockstep_and_snapshot_invariants(
        steps in prop::collection::vec(case_strategy(), 1..=24),
        since_query in prop_oneof![0u64..32u64, Just(u64::MAX)],
    ) {
        let mut bare = IngestGate::new(default_signers(), FRESHNESS);
        let mut observed = ObservedGate::new(default_signers(), FRESHNESS);
        let mut expected_rejections = 0usize;

        for (step_idx, (path_idx, kind, id)) in steps.into_iter().enumerate() {
            let path = IngressPath::ALL[path_idx];
            let env = make_envelope(kind, id);
            let now = BASE_NOW;

            let bare_res = bare.admit(path, &env, now);
            let obs_res = observed.admit(path, &env, now);
            prop_assert_eq!(obs_res.clone(), bare_res, "step {} outcome diverged", step_idx);

            if obs_res.is_err() {
                expected_rejections += 1;
            }
            prop_assert_eq!(observed.log().len(), expected_rejections);
        }

        let log = observed.log();
        prop_assert_eq!(log.verify_chain(), Ok(()));
        prop_assert_eq!(log.is_empty(), expected_rejections == 0);

        let counts = log.counts();
        prop_assert_eq!(counts.len(), REASON_CLASSES.len());
        let sum_classes: u64 = counts.values().copied().sum();
        prop_assert_eq!(sum_classes, log.len() as u64);

        let sum_paths: u64 = log.counts_by_path().values().copied().sum();
        prop_assert_eq!(sum_paths, log.len() as u64);

        let sum_scopes: u64 = log.counts_by_scope().values().copied().sum();
        prop_assert_eq!(sum_scopes, log.len() as u64);

        // Snapshot consistency
        let snap = observed.snapshot();
        prop_assert_eq!(snap.total_rejections, log.len());
        prop_assert_eq!(snap.head_digest, log.head());
        prop_assert_eq!(snap.counts_by_class, counts);
        if log.is_empty() {
            prop_assert_eq!(snap.head_digest, GENESIS);
            prop_assert_eq!(snap.first_observed_at, None);
            prop_assert_eq!(snap.last_observed_at, None);
        } else {
            prop_assert_eq!(snap.first_observed_at, Some(BASE_NOW));
            prop_assert_eq!(snap.last_observed_at, Some(BASE_NOW));
        }

        let manual_unbound = log
            .events()
            .iter()
            .filter(|e| matches!(e.key_status, KeyStatus::Unbound))
            .count();
        let manual_unsigned = log.events().iter().filter(|e| !e.signed).count();
        let manual_mismatch = log
            .events()
            .iter()
            .filter(|e| e.declared_digest != e.presented_digest)
            .count();
        prop_assert_eq!(snap.unbound_key_rejections, manual_unbound);
        prop_assert_eq!(snap.unsigned_rejections, manual_unsigned);
        prop_assert_eq!(snap.digest_mismatch_rejections, manual_mismatch);

        for ev in log.events() {
            prop_assert_eq!(ev.visibility, Visibility::LocalOnly);
            prop_assert_eq!(ev.policy_digest, observed.policy_digest());
        }

        // events_since boundary safety
        let tail = log.events_since(since_query);
        if let Ok(idx) = usize::try_from(since_query) {
            if idx <= log.len() {
                prop_assert_eq!(tail.len(), log.len() - idx);
            } else {
                prop_assert!(tail.is_empty());
            }
        } else {
            prop_assert!(tail.is_empty());
        }
    }

    #[test]
    fn prop_policy_digest_is_signer_order_invariant_and_sensitive(
        max_age in 1u64..=10_000u64,
        max_skew in 0u64..=1_000u64,
    ) {
        let s_fwd = vec![
            signer("alice", 7, &["sync", "query"]),
            signer("bob", 9, &["sync"]),
        ];
        let s_rev = vec![
            signer("bob", 9, &["sync"]),
            signer("alice", 7, &["query", "sync"]),
        ];
        let f1 = FreshnessWindow {
            max_age,
            max_future_skew: max_skew,
        };
        let f2 = FreshnessWindow {
            max_age: max_age.saturating_add(1),
            max_future_skew: max_skew,
        };
        prop_assert_eq!(policy_digest(&s_fwd, f1), policy_digest(&s_rev, f1));
        prop_assert_ne!(policy_digest(&s_fwd, f1), policy_digest(&s_fwd, f2));
    }

    #[test]
    fn prop_verify_chain_detects_sequence_and_link_tampering(
        count in 2usize..=6usize,
        tamper_pos in 0usize..6usize,
    ) {
        let tamper_idx = tamper_pos % count;
        let mut observed = ObservedGate::new(default_signers(), FRESHNESS);
        for i in 0..count {
            let env = make_envelope(CaseKind::Unsigned, i as u8);
            let _ = observed.admit(IngressPath::Remote, &env, BASE_NOW);
        }
        prop_assert_eq!(observed.log().verify_chain(), Ok(()));

        // Corrupt sequence at tamper_idx
        let mut seq_broken = observed.log().events().to_vec();
        seq_broken[tamper_idx].sequence = seq_broken[tamper_idx].sequence.wrapping_add(1);
        prop_assert_eq!(verify_chain(&seq_broken), Err(ChainError::Sequence(tamper_idx)));

        // Corrupt prev link at tamper_idx
        let mut link_broken = observed.log().events().to_vec();
        link_broken[tamper_idx].prev[0] ^= 0x01;
        prop_assert_eq!(verify_chain(&link_broken), Err(ChainError::Link(tamper_idx)));
    }

    #[test]
    fn prop_exporter_toggle_sees_only_enabled_refusals(
        before_n in 0usize..=3usize,
        during_n in 1usize..=4usize,
        after_n in 0usize..=3usize,
    ) {
        let mut observed = ObservedGate::new(default_signers(), FRESHNESS);
        prop_assert!(!observed.export_enabled());

        for i in 0..before_n {
            let _ = observed.admit(IngressPath::Local, &make_envelope(CaseKind::Unsigned, i as u8), BASE_NOW);
        }

        let seen = Rc::new(RefCell::new(Vec::new()));
        observed.enable_export(Box::new(VecExporter { seen: Rc::clone(&seen) }));
        prop_assert!(observed.export_enabled());

        for i in 0..during_n {
            let _ = observed.admit(
                IngressPath::Remote,
                &make_envelope(CaseKind::UnknownKey, (10 + i) as u8),
                BASE_NOW,
            );
        }

        let _ = observed.disable_export();
        prop_assert!(!observed.export_enabled());

        for i in 0..after_n {
            let _ = observed.admit(
                IngressPath::Hosted,
                &make_envelope(CaseKind::Unauthorized, (20 + i) as u8),
                BASE_NOW,
            );
        }

        prop_assert_eq!(observed.log().len(), before_n + during_n + after_n);
        prop_assert_eq!(seen.borrow().len(), during_n);
        prop_assert_eq!(observed.log().verify_chain(), Ok(()));
    }
}
