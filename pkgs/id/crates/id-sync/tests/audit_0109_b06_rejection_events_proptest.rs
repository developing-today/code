//! Property-based and boundary tests for `federation::slices::b06_rejection_events`.
//!
//! Verifies order-insensitive gate policy digests, hash-chained `LocalOnly`
//! rejection event recording, exporter hook lifecycle and rollback, tamper
//! detection (`ChainError::Sequence` and `ChainError::Link`), and snapshot
//! telemetry invariants.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b06_rejection_events::{
    ChainError, GENESIS, KeyStatus, ObservedGate, REASON_CLASSES, RejectionEvent,
    RejectionExporter, Visibility, policy_digest, reason_class, verify_chain,
};
use id_sync::federation::slices::b32_ingest_gate::{
    EventId, FreshnessWindow, IngressPath, RejectReason, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn make_auth(sk: &SigningKey, identity: &str, scope: &str) -> SignerAuthorization {
    let mut scopes = BTreeSet::new();
    scopes.insert(scope.to_owned());
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: sk.verifying_key().to_bytes(),
        scopes,
    }
}

struct RecordingExporter {
    seen: Rc<RefCell<Vec<u64>>>,
}

impl RejectionExporter for RecordingExporter {
    fn export(&mut self, event: &RejectionEvent) {
        self.seen.borrow_mut().push(event.sequence);
    }
}

fn path_strategy() -> impl Strategy<Value = IngressPath> {
    prop::sample::select(IngressPath::ALL.to_vec())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn policy_digest_is_signer_order_insensitive(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        max_age in any::<u64>(),
        max_future_skew in any::<u64>(),
    ) {
        let sk_a = SigningKey::from_bytes(&seed_a);
        let sk_b = SigningKey::from_bytes(&seed_b);
        let auth_a = make_auth(&sk_a, "alice", "sync:write");
        let auth_b = make_auth(&sk_b, "bob", "sync:read");
        let window = FreshnessWindow { max_age, max_future_skew };

        let d1 = policy_digest(&[auth_a.clone(), auth_b.clone()], window);
        let d2 = policy_digest(&[auth_b, auth_a], window);
        prop_assert_eq!(d1, d2);
    }

    #[test]
    fn observed_gate_records_chained_local_only_rejections(
        known_seed in any::<[u8; 32]>(),
        unknown_seed in any::<[u8; 32]>(),
        ev_ok in any::<EventId>(),
        ev_unsigned in any::<EventId>(),
        ev_unknown in any::<EventId>(),
        path in path_strategy(),
        now in 100u64..100_000u64,
    ) {
        prop_assume!(known_seed != unknown_seed);
        let known_sk = SigningKey::from_bytes(&known_seed);
        let unknown_sk = SigningKey::from_bytes(&unknown_seed);
        let auth = make_auth(&known_sk, "peer-alpha", "sync:write");
        let window = FreshnessWindow { max_age: 600, max_future_skew: 60 };
        let mut gate = ObservedGate::new(vec![auth], window);

        prop_assert!(gate.log().is_empty());
        prop_assert_eq!(gate.log().head(), GENESIS);
        prop_assert!(!gate.export_enabled());

        // Valid envelope admitted: no rejection logged.
        let valid = sign_envelope(&known_sk, "peer-alpha", "sync:write", b"ok", ev_ok, now);
        prop_assert!(gate.admit(path, &valid, now).is_ok());
        prop_assert_eq!(gate.log().len(), 0);
        prop_assert_eq!(gate.gate().admitted_count(), 1);

        // 1. Unsigned envelope -> logged with BoundTo key status and signed == false.
        let mut unsigned = sign_envelope(&known_sk, "peer-alpha", "sync:write", b"u", ev_unsigned, now);
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, now), Err(RejectReason::Unsigned));

        // 2. Unknown signer -> logged with Unbound key status.
        let unknown = sign_envelope(&unknown_sk, "stranger", "sync:write", b"k", ev_unknown, now);
        prop_assert_eq!(gate.admit(path, &unknown, now), Err(RejectReason::UnknownSigner));

        // 3. Replay of ev_ok -> logged as Replay.
        prop_assert_eq!(gate.admit(path, &valid, now), Err(RejectReason::Replay));

        prop_assert_eq!(gate.log().len(), 3);
        prop_assert_eq!(gate.log().verify_chain(), Ok(()));
        prop_assert_eq!(gate.log().events_since(1).len(), 2);
        prop_assert!(gate.log().events_since(3).is_empty());

        let events = gate.log().events();
        prop_assert_eq!(events[0].visibility, Visibility::LocalOnly);
        prop_assert_eq!(events[0].key_status.clone(), KeyStatus::BoundTo("peer-alpha".to_owned()));
        prop_assert!(!events[0].signed);
        prop_assert_eq!(events[0].prev, GENESIS);
        prop_assert_eq!(events[0].policy_digest, gate.policy_digest());
        prop_assert_eq!(events[1].key_status.clone(), KeyStatus::Unbound);
        prop_assert_eq!(events[1].prev, events[0].digest());
        prop_assert_eq!(events[2].prev, events[1].digest());

        let snap = gate.snapshot();
        prop_assert_eq!(snap.total_rejections, 3);
        prop_assert_eq!(snap.unbound_key_rejections, 1);
        prop_assert_eq!(snap.unsigned_rejections, 1);
        prop_assert_eq!(snap.head_digest, gate.log().head());
        prop_assert_eq!(snap.first_observed_at, Some(now));
        prop_assert_eq!(snap.last_observed_at, Some(now));
        prop_assert_eq!(snap.counts_by_class.get("unsigned"), Some(&1));
        prop_assert_eq!(snap.counts_by_class.get("unknown_signer"), Some(&1));
        prop_assert_eq!(snap.counts_by_class.get("replay"), Some(&1));
        prop_assert_eq!(gate.log().counts_by_path().values().sum::<u64>(), 3);
        let scope_counts = gate.log().counts_by_scope();
        prop_assert_eq!(scope_counts.get("sync:write"), Some(&3));
    }

    #[test]
    fn exporter_hook_lifecycle_and_tamper_detection(
        seed in any::<[u8; 32]>(),
        ev1 in any::<EventId>(),
        ev2 in any::<EventId>(),
        now in 100u64..100_000u64,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let auth = make_auth(&sk, "peer-a", "sync:write");
        let mut gate = ObservedGate::new(vec![auth], FreshnessWindow { max_age: 600, max_future_skew: 60 });

        let seen = Rc::new(RefCell::new(Vec::new()));
        gate.enable_export(Box::new(RecordingExporter { seen: Rc::clone(&seen) }));
        prop_assert!(gate.export_enabled());

        let mut u1 = sign_envelope(&sk, "peer-a", "sync:write", b"a", ev1, now);
        u1.signature = None;
        prop_assert!(gate.admit(IngressPath::Local, &u1, now).is_err());
        let seen_snapshot = seen.borrow();
        prop_assert_eq!(seen_snapshot.as_slice(), &[0]);

        let removed = gate.disable_export();
        prop_assert!(removed.is_some());
        prop_assert!(!gate.export_enabled());

        let mut u2 = sign_envelope(&sk, "peer-a", "sync:write", b"b", ev2, now);
        u2.signature = None;
        prop_assert!(gate.admit(IngressPath::Remote, &u2, now).is_err());
        let seen_snapshot = seen.borrow();
        prop_assert_eq!(seen_snapshot.as_slice(), &[0]);
        prop_assert_eq!(gate.log().len(), 2);
        prop_assert_eq!(gate.log().verify_chain(), Ok(()));

        // Tamper sequence number -> Sequence(1).
        let mut bad_seq = gate.log().events().to_vec();
        bad_seq[1].sequence = 99;
        prop_assert_eq!(verify_chain(&bad_seq), Err(ChainError::Sequence(1)));

        // Tamper earlier event field -> Link(1).
        let mut bad_link = gate.log().events().to_vec();
        bad_link[0].observed_at = bad_link[0].observed_at.saturating_add(1);
        prop_assert_eq!(verify_chain(&bad_link), Err(ChainError::Link(1)));
    }
}

#[test]
fn reason_classes_and_chain_error_display_are_complete() {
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
    assert!(!ChainError::Sequence(0).to_string().is_empty());
    assert!(!ChainError::Link(1).to_string().is_empty());
}
