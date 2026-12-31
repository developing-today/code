//! Property-based tests for `b06_rejection_events` hash-chained local
//! rejection logs, `verify_chain` tamper detection, order-invariant
//! `policy_digest`, optional `RejectionExporter` rollback, and observability
//! snapshots.
//!
//! Refs #4406, #25105.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b06_rejection_events::{
    ChainError, GENESIS, KeyStatus, ObservedGate, REASON_CLASSES, RejectionEvent,
    RejectionExporter, Visibility, has_ambiguous_key_bindings, policy_digest, verify_chain,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngressPath, RejectReason, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

struct VecExporter(Arc<Mutex<Vec<u64>>>);

impl RejectionExporter for VecExporter {
    fn export(&mut self, event: &RejectionEvent) {
        if let Ok(mut guard) = self.0.lock() {
            guard.push(event.sequence);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `ObservedGate::admit` records hash-chained `Visibility::LocalOnly` events
    /// on every B32 refusal while leaving the rejection log untouched on valid
    /// admissions.
    #[test]
    fn observed_gate_records_hash_chained_events_and_matches_b32_outcomes(
        alice_seed in any::<[u8; 32]>(),
        unknown_seed in any::<[u8; 32]>(),
        now in 500u64..10_000,
        path_idx in 0usize..5,
    ) {
        prop_assume!(alice_seed != unknown_seed);
        let alice_key = SigningKey::from_bytes(&alice_seed);
        let unknown_key = SigningKey::from_bytes(&unknown_seed);
        let path = IngressPath::ALL[path_idx];

        let auth = SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: alice_key.verifying_key().to_bytes(),
            scopes: BTreeSet::from(["fleet-1".to_owned()]),
        };
        let window = FreshnessWindow {
            max_age: 100,
            max_future_skew: 10,
        };
        let mut gate = ObservedGate::new(vec![auth], window);

        // 1. Valid envelope is admitted and appends no rejection event.
        let ok_env = sign_envelope(&alice_key, "alice", "fleet-1", b"ok", [1u8; 32], now);
        prop_assert!(gate.admit(path, &ok_env, now).is_ok());
        prop_assert!(gate.log().is_empty());
        prop_assert_eq!(gate.log().head(), GENESIS);

        // 2. Replay of [1u8; 32] -> Replay event with BoundTo("alice").
        prop_assert_eq!(gate.admit(path, &ok_env, now), Err(RejectReason::Replay));

        // 3. Unsigned envelope -> Unsigned event.
        let mut unsigned = sign_envelope(&alice_key, "alice", "fleet-1", b"u", [2u8; 32], now);
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, now), Err(RejectReason::Unsigned));

        // 4. Unknown signer -> UnknownSigner event with KeyStatus::Unbound.
        let unk_env = sign_envelope(&unknown_key, "mallory", "fleet-1", b"x", [3u8; 32], now);
        prop_assert_eq!(gate.admit(path, &unk_env, now), Err(RejectReason::UnknownSigner));

        // 5. Unauthorized scope -> NotAuthorized event.
        let bad_scope = sign_envelope(&alice_key, "alice", "fleet-other", b"s", [4u8; 32], now);
        prop_assert_eq!(
            gate.admit(path, &bad_scope, now),
            Err(RejectReason::NotAuthorized { scope: "fleet-other".to_owned() })
        );

        prop_assert_eq!(gate.log().len(), 4);
        prop_assert_eq!(gate.log().verify_chain(), Ok(()));
        prop_assert_eq!(&gate.log().events()[0].key_status, &KeyStatus::BoundTo("alice".to_owned()));
        prop_assert_eq!(&gate.log().events()[2].key_status, &KeyStatus::Unbound);
        for ev in gate.log().events() {
            prop_assert_eq!(ev.visibility, Visibility::LocalOnly);
            prop_assert_eq!(ev.policy_digest, gate.policy_digest());
        }
        prop_assert_eq!(gate.log().head(), gate.log().events()[3].digest());
    }

    /// `verify_chain` detects sequence gaps, earlier-event field tampering, and
    /// event reordering across multi-event logs.
    #[test]
    fn verify_chain_detects_sequence_gap_tampering_and_reordering(
        seed in any::<[u8; 32]>(),
        now in 100u64..10_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut gate = ObservedGate::new(
            Vec::new(),
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 10,
            },
        );
        for i in 0u8..3 {
            let env = sign_envelope(&key, "peer", "scope-1", &[i + 1], [i + 10; 32], now);
            prop_assert!(gate.admit(IngressPath::Remote, &env, now + u64::from(i)).is_err());
        }
        prop_assert_eq!(gate.log().verify_chain(), Ok(()));

        // Sequence gap at index 1.
        let mut gap = gate.log().events().to_vec();
        gap[1].sequence = 99;
        prop_assert_eq!(verify_chain(&gap), Err(ChainError::Sequence(1)));

        // Tampering event 0 breaks link at index 1.
        let mut tampered = gate.log().events().to_vec();
        tampered[0].observed_at = tampered[0].observed_at.wrapping_add(1);
        prop_assert_eq!(verify_chain(&tampered), Err(ChainError::Link(1)));

        // Reordering swaps sequence 0 and 1.
        let mut reordered = gate.log().events().to_vec();
        reordered.swap(0, 1);
        prop_assert_eq!(verify_chain(&reordered), Err(ChainError::Sequence(0)));
    }

    /// `policy_digest` is invariant to signer table ordering and sensitive to
    /// freshness window parameters.
    #[test]
    fn policy_digest_is_signer_order_invariant_and_sensitive_to_window(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        max_age in 1u64..10_000,
        skew in 0u64..1_000,
    ) {
        prop_assume!(k1 != k2);
        let s1 = SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: k1,
            scopes: BTreeSet::from(["s1".to_owned()]),
        };
        let s2 = SignerAuthorization {
            identity: "bob".to_owned(),
            verifying_key: k2,
            scopes: BTreeSet::from(["s2".to_owned()]),
        };
        let w1 = FreshnessWindow {
            max_age,
            max_future_skew: skew,
        };
        let w2 = FreshnessWindow {
            max_age: max_age + 1,
            max_future_skew: skew,
        };
        prop_assert_eq!(
            policy_digest(&[s1.clone(), s2.clone()], w1),
            policy_digest(&[s2.clone(), s1.clone()], w1)
        );
        prop_assert_ne!(
            policy_digest(&[s1, s2], w1),
            policy_digest(&[
                SignerAuthorization {
                    identity: "alice".to_owned(),
                    verifying_key: k1,
                    scopes: BTreeSet::from(["s1".to_owned()]),
                },
                SignerAuthorization {
                    identity: "bob".to_owned(),
                    verifying_key: k2,
                    scopes: BTreeSet::from(["s2".to_owned()]),
                },
            ], w2)
        );
    }

    /// Installing and disabling a `RejectionExporter` toggles export cleanly
    /// without altering fail-closed gate decisions or local recording.
    #[test]
    fn observed_gate_exporter_toggle_preserves_fail_closed_local_logging(
        seed in any::<[u8; 32]>(),
        now in 100u64..10_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut gate = ObservedGate::new(
            Vec::new(),
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 10,
            },
        );
        prop_assert!(!gate.export_enabled());

        let exported = Arc::new(Mutex::new(Vec::new()));
        gate.enable_export(Box::new(VecExporter(Arc::clone(&exported))));
        prop_assert!(gate.export_enabled());

        let e1 = sign_envelope(&key, "p", "s", b"1", [1u8; 32], now);
        prop_assert!(gate.admit(IngressPath::Remote, &e1, now).is_err());

        let prev = gate.disable_export();
        prop_assert!(prev.is_some());
        prop_assert!(!gate.export_enabled());

        let e2 = sign_envelope(&key, "p", "s", b"2", [2u8; 32], now);
        prop_assert!(gate.admit(IngressPath::Local, &e2, now + 1).is_err());

        // Both recorded locally; only seq 0 was exported.
        prop_assert_eq!(gate.log().len(), 2);
        let exported_guard = exported.lock().unwrap();
        prop_assert_eq!(exported_guard.as_slice(), &[0u64]);
    }

    /// `RejectionLog::snapshot`, `counts_by_path`, `counts_by_scope`, `events_since`,
    /// and `has_ambiguous_key_bindings` reflect exact log and signer-table state.
    #[test]
    fn rejection_log_snapshot_counts_tail_and_ambiguous_bindings(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        now in 100u64..10_000,
    ) {
        prop_assume!(k1 != k2);
        let a1 = SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: k1,
            scopes: BTreeSet::from(["s".to_owned()]),
        };
        let a2 = SignerAuthorization {
            identity: "bob".to_owned(),
            verifying_key: k2,
            scopes: BTreeSet::from(["s".to_owned()]),
        };
        let conflict = SignerAuthorization {
            identity: "mallory".to_owned(),
            verifying_key: k1,
            scopes: BTreeSet::from(["s".to_owned()]),
        };
        prop_assert!(!has_ambiguous_key_bindings(&[a1.clone(), a2]));
        prop_assert!(has_ambiguous_key_bindings(&[a1, conflict]));

        let mut gate = ObservedGate::new(
            Vec::new(),
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 10,
            },
        );
        let key = SigningKey::from_bytes(&k1);
        let mut e1 = sign_envelope(&key, "alice", "scope-a", b"p1", [1u8; 32], now);
        e1.signature = None;
        let mut e2 = sign_envelope(&key, "bob", "scope-b", b"p2", [2u8; 32], now);
        e2.payload_digest[0] ^= 0xFF;

        prop_assert!(gate.admit(IngressPath::Local, &e1, now).is_err());
        prop_assert!(gate.admit(IngressPath::Hosted, &e2, now + 5).is_err());

        let snap = gate.snapshot();
        prop_assert_eq!(snap.total_rejections, 2);
        prop_assert_eq!(snap.distinct_signers, 2);
        prop_assert_eq!(snap.distinct_scopes, 2);
        prop_assert_eq!(snap.unsigned_rejections, 1);
        prop_assert_eq!(snap.digest_mismatch_rejections, 1);
        prop_assert_eq!(snap.first_observed_at, Some(now));
        prop_assert_eq!(snap.last_observed_at, Some(now + 5));
        prop_assert_eq!(snap.counts_by_class.len(), REASON_CLASSES.len());
        let counts_by_path = gate.log().counts_by_path();
        let counts_by_scope = gate.log().counts_by_scope();
        prop_assert_eq!(counts_by_path.get("local"), Some(&1));
        prop_assert_eq!(counts_by_path.get("hosted"), Some(&1));
        prop_assert_eq!(counts_by_scope.get("scope-a"), Some(&1));
        prop_assert_eq!(counts_by_scope.get("scope-b"), Some(&1));
        prop_assert_eq!(gate.log().events_since(0).len(), 2);
        prop_assert_eq!(gate.log().events_since(1).len(), 1);
        prop_assert!(gate.log().events_since(2).is_empty());
        prop_assert!(gate.log().events_since(u64::MAX).is_empty());
    }
}
