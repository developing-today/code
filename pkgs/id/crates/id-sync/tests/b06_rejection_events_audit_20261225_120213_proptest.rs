#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_sync::federation::slices::b06_rejection_events`.
//!
//! Covers order-independent `policy_digest` determinism, outcome-neutral
//! `ObservedGate` wrapping of `IngestGate`, hash-chained `RejectionLog`
//! integrity and tamper detection (`ChainError::Sequence` / `ChainError::Link`),
//! `events_since` boundary slicing (including `u64::MAX`), snapshot/counter
//! consistency, and optional `RejectionExporter` lifecycle.
//!
//! Refs #4406, #20785.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b06_rejection_events::{
    ChainError, GENESIS, KeyStatus, ObservedGate, REASON_CLASSES, RejectionEvent,
    RejectionExporter, Visibility, policy_digest, verify_chain,
};
use id_sync::federation::slices::b32_ingest_gate::{
    EventId, FreshnessWindow, IngressPath, RejectReason, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

struct VecExporter(Arc<Mutex<Vec<u64>>>);

impl RejectionExporter for VecExporter {
    fn export(&mut self, event: &RejectionEvent) {
        self.0.lock().unwrap().push(event.sequence);
    }
}

fn arb_path() -> impl Strategy<Value = IngressPath> {
    prop::sample::select(&IngressPath::ALL[..])
}

fn make_auth(key: &SigningKey, identity: &str, scopes: &[&str]) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        scopes: scopes
            .iter()
            .map(|s| (*s).to_owned())
            .collect::<BTreeSet<_>>(),
    }
}

proptest! {
    #[test]
    fn prop_policy_digest_is_order_independent_and_sensitive_to_window(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        max_age in 1u64..=10_000,
        max_future_skew in 0u64..=1_000,
    ) {
        prop_assume!(seed_a != seed_b);
        let auth_a = make_auth(&SigningKey::from_bytes(&seed_a), "alice", &["s1", "s2"]);
        let auth_b = make_auth(&SigningKey::from_bytes(&seed_b), "bob", &["s3"]);
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };

        let d1 = policy_digest(&[auth_a.clone(), auth_b.clone()], window);
        let d2 = policy_digest(&[auth_b.clone(), auth_a.clone()], window);
        prop_assert_eq!(d1, d2);

        let window_changed = FreshnessWindow {
            max_age: max_age + 1,
            max_future_skew,
        };
        let d3 = policy_digest(&[auth_a, auth_b], window_changed);
        prop_assert_ne!(d1, d3);
    }

    #[test]
    fn prop_observed_gate_chains_refusals_exports_and_detects_tampering(
        seed in any::<[u8; 32]>(),
        unknown_seed in any::<[u8; 32]>(),
        ev1 in any::<EventId>(),
        ev2 in any::<EventId>(),
        ev3 in any::<EventId>(),
        p1 in arb_path(),
        p2 in arb_path(),
        p3 in arb_path(),
    ) {
        prop_assume!(seed != unknown_seed);
        let key = SigningKey::from_bytes(&seed);
        let unknown_key = SigningKey::from_bytes(&unknown_seed);
        let window = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };

        let mut gate = ObservedGate::new(vec![make_auth(&key, "alice", &["ok"])], window);
        prop_assert!(!gate.export_enabled());
        prop_assert!(gate.log().is_empty());
        prop_assert_eq!(gate.log().head(), GENESIS);
        prop_assert_eq!(gate.log().verify_chain(), Ok(()));

        let exported = Arc::new(Mutex::new(Vec::new()));
        gate.enable_export(Box::new(VecExporter(Arc::clone(&exported))));
        prop_assert!(gate.export_enabled());

        // 1. Refusal: Unsigned (bound key).
        let mut unsigned = sign_envelope(&key, "alice", "ok", b"data", ev1, 1_000);
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(p1, &unsigned, 1_000), Err(RejectReason::Unsigned));

        // 2. Refusal: UnknownSigner (unbound key).
        let unknown = sign_envelope(&unknown_key, "mallory", "ok", b"data", ev2, 1_005);
        prop_assert_eq!(gate.admit(p2, &unknown, 1_005), Err(RejectReason::UnknownSigner));

        // 3. Valid admission must not append to the rejection log.
        let valid = sign_envelope(&key, "alice", "ok", b"data", ev3, 1_010);
        prop_assert!(gate.admit(p3, &valid, 1_010).is_ok());
        prop_assert_eq!(gate.gate().admitted_count(), 1);
        prop_assert_eq!(gate.log().len(), 2);

        // Disable exporter, then trigger Replay refusal: logged locally, not exported.
        prop_assert!(gate.disable_export().is_some());
        prop_assert!(!gate.export_enabled());
        prop_assert_eq!(gate.admit(p3, &valid, 1_012), Err(RejectReason::Replay));

        prop_assert_eq!(gate.log().len(), 3);
        prop_assert_eq!(gate.log().verify_chain(), Ok(()));
        prop_assert_eq!(&*exported.lock().unwrap(), &vec![0u64, 1u64]);

        // Verify local-only visibility, key status, and policy digest on every event.
        let events = gate.log().events();
        prop_assert_eq!(&events[0].key_status, &KeyStatus::BoundTo("alice".to_owned()));
        prop_assert_eq!(&events[1].key_status, &KeyStatus::Unbound);
        for ev in events {
            prop_assert_eq!(ev.visibility, Visibility::LocalOnly);
            prop_assert_eq!(ev.policy_digest, gate.policy_digest());
        }

        // Snapshot & counts invariants.
        let snap = gate.snapshot();
        prop_assert_eq!(snap.total_rejections, 3);
        prop_assert_eq!(snap.unsigned_rejections, 1);
        prop_assert_eq!(snap.unbound_key_rejections, 1);
        prop_assert_eq!(snap.first_observed_at, Some(1_000));
        prop_assert_eq!(snap.last_observed_at, Some(1_012));
        prop_assert_eq!(snap.head_digest, gate.log().head());
        prop_assert_eq!(snap.counts_by_class.len(), REASON_CLASSES.len());
        let sum_classes: u64 = snap.counts_by_class.values().sum();
        prop_assert_eq!(sum_classes, 3);
        let sum_paths: u64 = gate.log().counts_by_path().values().sum();
        prop_assert_eq!(sum_paths, 3);
        let sum_scopes: u64 = gate.log().counts_by_scope().values().sum();
        prop_assert_eq!(sum_scopes, 3);

        // events_since boundary slicing including u64::MAX.
        prop_assert_eq!(gate.log().events_since(0).len(), 3);
        prop_assert_eq!(gate.log().events_since(2).len(), 1);
        prop_assert!(gate.log().events_since(3).is_empty());
        prop_assert!(gate.log().events_since(u64::MAX).is_empty());

        // Tamper detection: mutating event 0 breaks link at index 1.
        let mut tampered_link = events.to_vec();
        tampered_link[0].observed_at = tampered_link[0].observed_at.wrapping_add(1);
        prop_assert_eq!(verify_chain(&tampered_link), Err(ChainError::Link(1)));

        // Tamper detection: altering sequence at index 2 breaks Sequence(2).
        let mut tampered_seq = events.to_vec();
        tampered_seq[2].sequence = 99;
        prop_assert_eq!(verify_chain(&tampered_seq), Err(ChainError::Sequence(2)));
    }
}
