//! Property-based tests for `federation::slices::b06_rejection_events` (#10247).
//!
//! Covers order-independent `policy_digest`, hash-chained `ObservedGate`
//! refusal recording, per-class/per-path/snapshot invariants, `verify_chain`
//! tamper detection, and outcome-neutral `RejectionExporter` toggling.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b06_rejection_events::{
    ChainError, GENESIS, KeyStatus, ObservedGate, REASON_CLASSES, RejectionEvent,
    RejectionExporter, Visibility, policy_digest, reason_class, verify_chain,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngressPath, RejectReason, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

struct VecExporter {
    seen: Arc<Mutex<Vec<u64>>>,
}

impl RejectionExporter for VecExporter {
    fn export(&mut self, event: &RejectionEvent) {
        self.seen.lock().unwrap().push(event.sequence);
    }
}

fn arb_seed() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_path() -> impl Strategy<Value = IngressPath> {
    prop::sample::select(IngressPath::ALL.to_vec())
}

fn make_auth(seed: [u8; 32], identity: &str, scopes: &[&str]) -> (SigningKey, SignerAuthorization) {
    let sk = SigningKey::from_bytes(&seed);
    let auth = SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: sk.verifying_key().to_bytes(),
        scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
    };
    (sk, auth)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn policy_digest_is_order_independent_and_freshness_sensitive(
        s1 in arb_seed(),
        s2 in arb_seed(),
        max_age in 1u64..10_000,
        max_skew in 0u64..1_000,
    ) {
        let (_, a1) = make_auth(s1, "alice", &["sync", "meta"]);
        let (_, a2) = make_auth(s2, "bob", &["sync"]);
        let w = FreshnessWindow {
            max_age,
            max_future_skew: max_skew,
        };
        let d_ab = policy_digest(&[a1.clone(), a2.clone()], w);
        let d_ba = policy_digest(&[a2.clone(), a1.clone()], w);
        prop_assert_eq!(d_ab, d_ba);

        let w_other = FreshnessWindow {
            max_age: max_age.saturating_add(1),
            max_future_skew: max_skew,
        };
        prop_assert_ne!(d_ab, policy_digest(&[a1, a2], w_other));
    }

    #[test]
    fn observed_gate_chains_refusals_and_preserves_counts_and_snapshot(
        seed_good in arb_seed(),
        seed_other in arb_seed(),
        modes in prop::collection::vec((0u8..8, arb_path()), 1..=12),
        base_now in 1_000u64..10_000,
    ) {
        prop_assume!(seed_good != seed_other);

        let (sk_good, auth_good) = make_auth(seed_good, "alice", &["allowed"]);
        let (sk_other, _) = make_auth(seed_other, "mallory", &["allowed"]);
        let freshness = FreshnessWindow {
            max_age: 100,
            max_future_skew: 10,
        };
        let mut gate = ObservedGate::new(vec![auth_good], freshness);
        prop_assert!(gate.log().is_empty());
        prop_assert_eq!(gate.log().head(), GENESIS);

        for (i, (mode, path)) in modes.iter().enumerate() {
            let now = base_now + (i as u64);
            let mut event_id = [0u8; 32];
            event_id[0] = i as u8;
            event_id[1] = *mode;

            let mut env = sign_envelope(&sk_good, "alice", "allowed", b"payload", event_id, now);
            let expected_class = match mode {
                0 => {
                    env.signature = None;
                    "unsigned"
                }
                1 => {
                    env = sign_envelope(&sk_other, "mallory", "allowed", b"payload", event_id, now);
                    "unknown_signer"
                }
                2 => {
                    env = sign_envelope(&sk_good, "impostor", "allowed", b"payload", event_id, now);
                    "signer_mismatch"
                }
                3 => {
                    if let Some(sig) = env.signature.as_mut() {
                        sig[0] ^= 0xff;
                    }
                    "invalid_signature"
                }
                4 => {
                    env = sign_envelope(&sk_good, "alice", "allowed", b"", event_id, now);
                    "semantic_invalid"
                }
                5 => {
                    env = sign_envelope(&sk_good, "alice", "forbidden", b"payload", event_id, now);
                    "not_authorized"
                }
                6 => {
                    env = sign_envelope(
                        &sk_good,
                        "alice",
                        "allowed",
                        b"payload",
                        event_id,
                        now.saturating_sub(200),
                    );
                    "stale"
                }
                _ => {
                    env = sign_envelope(
                        &sk_good,
                        "alice",
                        "allowed",
                        b"payload",
                        event_id,
                        now + 50,
                    );
                    "future_skew"
                }
            };

            let err = gate.admit(*path, &env, now).unwrap_err();
            prop_assert_eq!(reason_class(&err), expected_class);
            prop_assert!(REASON_CLASSES.contains(&expected_class));
        }

        // Refusals never admit anything.
        prop_assert_eq!(gate.gate().admitted_count(), 0);
        prop_assert_eq!(gate.log().len(), modes.len());
        prop_assert!(gate.log().verify_chain().is_ok());

        for (idx, event) in gate.log().events().iter().enumerate() {
            prop_assert_eq!(event.sequence, idx as u64);
            prop_assert_eq!(event.visibility, Visibility::LocalOnly);
            prop_assert_eq!(event.policy_digest, gate.policy_digest());
            prop_assert_eq!(event.class(), reason_class(&event.reason));
            if event.reason == RejectReason::UnknownSigner {
                prop_assert_eq!(&event.key_status, &KeyStatus::Unbound);
            }
        }

        let counts = gate.log().counts();
        prop_assert_eq!(counts.len(), REASON_CLASSES.len());
        let sum_class: u64 = counts.values().sum();
        prop_assert_eq!(sum_class, modes.len() as u64);

        let sum_path: u64 = gate.log().counts_by_path().values().sum();
        prop_assert_eq!(sum_path, modes.len() as u64);

        let snap = gate.snapshot();
        prop_assert_eq!(snap.total_rejections, modes.len());
        prop_assert_eq!(snap.head_digest, gate.log().head());
        prop_assert_eq!(snap.counts_by_class, counts);
        prop_assert_eq!(gate.log().events_since(0).len(), modes.len());
        prop_assert_eq!(gate.log().events_since(modes.len() as u64).len(), 0);
    }

    #[test]
    fn verify_chain_detects_sequence_and_link_tampering(
        seed in arb_seed(),
        count in 2usize..=6,
        tamper_idx in any::<usize>(),
    ) {
        let (sk, auth) = make_auth(seed, "alice", &["s"]);
        let mut gate = ObservedGate::new(
            vec![auth],
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 5,
            },
        );
        for i in 0..count {
            let mut env = sign_envelope(&sk, "alice", "s", b"p", [i as u8; 32], 100);
            env.signature = None;
            let _ = gate.admit(IngressPath::Remote, &env, 100);
        }

        let idx = tamper_idx % count;
        let mut seq_tampered = gate.log().events().to_vec();
        seq_tampered[idx].sequence = seq_tampered[idx].sequence.wrapping_add(1);
        prop_assert_eq!(verify_chain(&seq_tampered), Err(ChainError::Sequence(idx)));

        let mut link_tampered = gate.log().events().to_vec();
        link_tampered[idx].prev[0] ^= 0x01;
        prop_assert_eq!(verify_chain(&link_tampered), Err(ChainError::Link(idx)));
    }

    #[test]
    fn exporter_toggle_is_outcome_neutral_and_tracks_enabled_window(
        seed in arb_seed(),
        before in 1usize..=4,
        during in 1usize..=4,
        after in 1usize..=4,
    ) {
        let (sk, auth) = make_auth(seed, "alice", &["s"]);
        let mut gate = ObservedGate::new(
            vec![auth],
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 5,
            },
        );
        prop_assert!(!gate.export_enabled());

        let mut seq_counter = 0u8;
        let mut refuse_one = |g: &mut ObservedGate| {
            let mut env = sign_envelope(&sk, "alice", "s", b"p", [seq_counter; 32], 100);
            seq_counter = seq_counter.wrapping_add(1);
            env.signature = None;
            g.admit(IngressPath::Local, &env, 100)
        };

        for _ in 0..before {
            prop_assert_eq!(refuse_one(&mut gate), Err(RejectReason::Unsigned));
        }

        let exported = Arc::new(Mutex::new(Vec::new()));
        gate.enable_export(Box::new(VecExporter {
            seen: Arc::clone(&exported),
        }));
        prop_assert!(gate.export_enabled());

        for _ in 0..during {
            prop_assert_eq!(refuse_one(&mut gate), Err(RejectReason::Unsigned));
        }

        let removed = gate.disable_export();
        prop_assert!(removed.is_some());
        prop_assert!(!gate.export_enabled());

        for _ in 0..after {
            prop_assert_eq!(refuse_one(&mut gate), Err(RejectReason::Unsigned));
        }

        let total = before + during + after;
        prop_assert_eq!(gate.log().len(), total);
        prop_assert!(gate.log().verify_chain().is_ok());

        let seen = exported.lock().unwrap().clone();
        let expected: Vec<u64> = (before as u64..(before + during) as u64).collect();
        prop_assert_eq!(seen, expected);

        let unique_scopes: BTreeSet<String> = gate.log().counts_by_scope().keys().cloned().collect();
        prop_assert_eq!(unique_scopes.len(), 1);
    }
}
