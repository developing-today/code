//! Property-based tests for `id_sync::federation::slices::b06_rejection_events`.
//!
//! Covers `policy_digest` permutation invariance, `ObservedGate` outcome-neutrality
//! (admitted envelopes leave the rejection log untouched; refused envelopes append
//! one hash-chained `Visibility::LocalOnly` event), `RejectionLog::counts` and
//! `verify_chain` tamper detection, and `RejectionExporter` enable/disable rollback.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b06_rejection_events::{
    ChainError, GENESIS, KeyStatus, ObservedGate, REASON_CLASSES, RejectionEvent,
    RejectionExporter, Visibility, policy_digest, verify_chain,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngressPath, RejectReason, SignerAuthorization, payload_digest, sign_envelope,
};
use proptest::prelude::*;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn auth(seed: u8, identity: &str, scopes: &[&str]) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: key(seed).verifying_key().to_bytes(),
        scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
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

struct VecExporter {
    seen: Arc<Mutex<Vec<RejectionEvent>>>,
}

impl RejectionExporter for VecExporter {
    fn export(&mut self, event: &RejectionEvent) {
        self.seen.lock().unwrap().push(event.clone());
    }
}

proptest! {
    /// `policy_digest` is invariant to signer table ordering and changes when the
    /// freshness window changes.
    #[test]
    fn policy_digest_is_order_invariant_and_window_sensitive(
        seeds in prop::collection::vec(1u8..=50u8, 1..8),
        max_age in 1u64..10_000u64,
        max_skew in 0u64..1_000u64,
    ) {
        let signers: Vec<SignerAuthorization> = seeds
            .iter()
            .enumerate()
            .map(|(i, &s)| auth(s, &format!("node:{i}:{s}"), &["sync/a", "sync/b"]))
            .collect();
        let mut reversed = signers.clone();
        reversed.reverse();

        let w1 = FreshnessWindow {
            max_age,
            max_future_skew: max_skew,
        };
        let w2 = FreshnessWindow {
            max_age: max_age.saturating_add(1),
            max_future_skew: max_skew,
        };

        prop_assert_eq!(policy_digest(&signers, w1), policy_digest(&reversed, w1));
        prop_assert_ne!(policy_digest(&signers, w1), policy_digest(&signers, w2));
    }

    /// `ObservedGate` leaves the rejection log untouched on admission, appends a
    /// `Visibility::LocalOnly` chained event on every refusal across all ingress
    /// paths, preserves per-class count sums, and detects sequence/link tampering.
    #[test]
    fn observed_gate_records_chained_refusals_and_detects_tampering(
        steps in prop::collection::vec((arb_path(), 0u8..8u8, any::<[u8; 4]>()), 1..16),
        now in 1_000u64..5_000u64,
    ) {
        let alice = auth(11, "node:alice", &["sync/ok"]);
        let bob = auth(22, "node:bob", &["sync/ok"]);
        let window = FreshnessWindow {
            max_age: 100,
            max_future_skew: 50,
        };

        let mut gate = ObservedGate::new(vec![alice, bob], window);
        let exported = Arc::new(Mutex::new(Vec::new()));
        gate.enable_export(Box::new(VecExporter {
            seen: Arc::clone(&exported),
        }));
        prop_assert!(gate.export_enabled());
        prop_assert_eq!(gate.log().head(), GENESIS);

        let mut expected_rejects = 0usize;
        let mut admitted_ids: BTreeSet<[u8; 32]> = BTreeSet::new();

        for (idx, (path, kind, payload_arr)) in steps.into_iter().enumerate() {
            let mut event_id = [0u8; 32];
            event_id[0] = (idx as u8).wrapping_add(1);
            let payload = payload_arr.to_vec();

            let env = match kind {
                // 0: valid admission
                0 => sign_envelope(&key(11), "node:alice", "sync/ok", &payload, event_id, now),
                // 1: unsigned
                1 => {
                    let mut e = sign_envelope(&key(11), "node:alice", "sync/ok", &payload, event_id, now);
                    e.signature = None;
                    e
                }
                // 2: unknown signer key
                2 => sign_envelope(&key(99), "node:mallory", "sync/ok", &payload, event_id, now),
                // 3: signer mismatch (alice key claiming bob identity)
                3 => sign_envelope(&key(11), "node:bob", "sync/ok", &payload, event_id, now),
                // 4: invalid signature
                4 => {
                    let mut e = sign_envelope(&key(11), "node:alice", "sync/ok", &payload, event_id, now);
                    if let Some(sig) = &mut e.signature {
                        sig[0] ^= 0xFF;
                    }
                    e
                }
                // 5: unauthorized scope
                5 => sign_envelope(&key(11), "node:alice", "sync/denied", &payload, event_id, now),
                // 6: stale timestamp
                6 => sign_envelope(&key(11), "node:alice", "sync/ok", &payload, event_id, now - 200),
                // 7: future skew
                _ => sign_envelope(&key(11), "node:alice", "sync/ok", &payload, event_id, now + 200),
            };

            let res = gate.admit(path, &env, now);
            if kind == 0 && admitted_ids.insert(event_id) {
                prop_assert!(res.is_ok());
            } else {
                prop_assert!(res.is_err());
                expected_rejects += 1;
                let last = gate.log().events().last().unwrap();
                prop_assert_eq!(last.visibility, Visibility::LocalOnly);
                prop_assert_eq!(last.path, path);
                prop_assert_eq!(last.observed_at, now);
                prop_assert_eq!(last.policy_digest, gate.policy_digest());
                prop_assert_eq!(last.presented_digest, payload_digest(&payload));
                if kind == 2 {
                    prop_assert_eq!(&last.key_status, &KeyStatus::Unbound);
                } else {
                    prop_assert_eq!(&last.key_status, &KeyStatus::BoundTo("node:alice".to_owned()));
                }
            }
        }

        // Disable export and verify rollback leaves refusal recording intact.
        let _ = gate.disable_export();
        prop_assert!(!gate.export_enabled());

        let log = gate.log();
        prop_assert_eq!(log.len(), expected_rejects);
        prop_assert_eq!(log.is_empty(), expected_rejects == 0);
        prop_assert_eq!(log.verify_chain(), Ok(()));

        let exported_events = exported.lock().unwrap().clone();
        prop_assert_eq!(exported_events.as_slice(), log.events());

        let counts = log.counts();
        prop_assert_eq!(counts.len(), REASON_CLASSES.len());
        let sum: u64 = counts.values().sum();
        prop_assert_eq!(sum, expected_rejects as u64);

        // Tampering with sequence or prev breaks verify_chain at index 0.
        if !log.is_empty() {
            let mut bad_seq = log.events().to_vec();
            bad_seq[0].sequence = 99;
            prop_assert_eq!(verify_chain(&bad_seq), Err(ChainError::Sequence(0)));

            let mut bad_link = log.events().to_vec();
            bad_link[0].prev[0] ^= 0x01;
            prop_assert_eq!(verify_chain(&bad_link), Err(ChainError::Link(0)));
        }

        // Verify a replay rejection is also recorded after disabling export.
        if let Some(&first_admitted) = admitted_ids.iter().next() {
            let replay_env = sign_envelope(&key(11), "node:alice", "sync/ok", b"x", first_admitted, now);
            prop_assert_eq!(
                gate.admit(IngressPath::Remote, &replay_env, now),
                Err(RejectReason::Replay)
            );
            prop_assert_eq!(gate.log().len(), expected_rejects + 1);
            prop_assert_eq!(gate.log().verify_chain(), Ok(()));
            // Exporter was disabled, so exported count did not increase.
            prop_assert_eq!(exported.lock().unwrap().len(), expected_rejects);
        }
    }
}
