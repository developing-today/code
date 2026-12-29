//! Property-based tests for `federation::slices::b06_rejection_events`
//! (Refs #10247, #4406).

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use id_sync::federation::slices::b06_rejection_events::{
    ChainError, GENESIS, KeyStatus, ObservedGate, REASON_CLASSES, RejectionEvent,
    RejectionExporter, Visibility, policy_digest, reason_class, verify_chain,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, FreshnessWindow, IngressPath, RejectReason, SignerAuthorization, payload_digest,
};
use proptest::prelude::*;

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

struct RecordingExporter {
    seen: Arc<Mutex<Vec<RejectionEvent>>>,
}

impl RejectionExporter for RecordingExporter {
    fn export(&mut self, event: &RejectionEvent) {
        if let Ok(mut guard) = self.seen.lock() {
            guard.push(event.clone());
        }
    }
}

fn unsigned_envelope(
    signer: String,
    key: [u8; 32],
    scope: String,
    payload: Vec<u8>,
    mismatch_digest: bool,
    event_id: [u8; 32],
    issued_at: u64,
) -> Envelope {
    let mut declared = payload_digest(&payload);
    if mismatch_digest {
        declared[0] ^= 0xFF;
    }
    Envelope {
        signer,
        verifying_key: key,
        signature: None,
        scope,
        payload,
        payload_digest: declared,
        event_id,
        issued_at,
    }
}

proptest! {
    #[test]
    fn prop_policy_digest_is_signer_order_invariant_and_freshness_sensitive(
        keys in prop::collection::vec(any::<[u8; 32]>(), 1..=6),
        max_age in 1u64..10_000,
        max_future_skew in 0u64..5_000,
    ) {
        let signers: Vec<SignerAuthorization> = keys
            .iter()
            .enumerate()
            .map(|(i, k)| {
                let mut scopes = BTreeSet::new();
                scopes.insert(format!("scope/{}", i % 3));
                SignerAuthorization {
                    identity: format!("peer-{i}"),
                    verifying_key: *k,
                    scopes,
                }
            })
            .collect();
        let mut reversed = signers.clone();
        reversed.reverse();

        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let d1 = policy_digest(&signers, freshness);
        let d2 = policy_digest(&reversed, freshness);
        prop_assert_eq!(d1, d2);

        let shifted = FreshnessWindow {
            max_age: max_age.saturating_add(1),
            max_future_skew,
        };
        prop_assert_ne!(d1, policy_digest(&signers, shifted));
    }

    #[test]
    fn prop_observed_gate_hash_chain_counts_snapshot_and_tamper_detection(
        bound_key in any::<[u8; 32]>(),
        unbound_key in any::<[u8; 32]>(),
        events_spec in prop::collection::vec(
            (
                arb_ingress_path(),
                any::<bool>(),
                any::<bool>(),
                "[a-z]{1,6}",
                prop::collection::vec(any::<u8>(), 1..=16),
                any::<[u8; 32]>(),
                1u64..10_000,
            ),
            1..=8
        ),
        since_offset in 0u64..12,
    ) {
        prop_assume!(bound_key != unbound_key);

        let mut scopes = BTreeSet::new();
        scopes.insert("alpha".to_owned());
        let signers = vec![SignerAuthorization {
            identity: "bound-peer".to_owned(),
            verifying_key: bound_key,
            scopes,
        }];
        let freshness = FreshnessWindow {
            max_age: 600,
            max_future_skew: 60,
        };
        let mut gate = ObservedGate::new(signers, freshness);
        prop_assert_eq!(gate.log().head(), GENESIS);
        prop_assert!(gate.log().is_empty());
        prop_assert!(!gate.export_enabled());

        let mut expected_unbound = 0usize;
        let mut expected_mismatch = 0usize;
        let mut expected_prev = GENESIS;

        for (idx, (path, use_bound, mismatch, scope, payload, event_id, now)) in
            events_spec.iter().enumerate()
        {
            let key = if *use_bound { bound_key } else { unbound_key };
            if !*use_bound {
                expected_unbound += 1;
            }
            if *mismatch {
                expected_mismatch += 1;
            }
            let env = unsigned_envelope(
                format!("claimed-{idx}"),
                key,
                scope.clone(),
                payload.clone(),
                *mismatch,
                *event_id,
                *now,
            );
            let res = gate.admit(*path, &env, *now);
            prop_assert_eq!(res, Err(RejectReason::Unsigned));
            prop_assert_eq!(reason_class(&RejectReason::Unsigned), "unsigned");

            let Some(recorded) = gate.log().events().last() else {
                return Err(TestCaseError::fail("expected recorded rejection event"));
            };
            prop_assert_eq!(recorded.sequence, idx as u64);
            prop_assert_eq!(recorded.prev, expected_prev);
            prop_assert_eq!(recorded.observed_at, *now);
            prop_assert_eq!(recorded.policy_digest, gate.policy_digest());
            prop_assert_eq!(recorded.presented_digest, payload_digest(payload));
            prop_assert_eq!(recorded.visibility, Visibility::LocalOnly);
            prop_assert!(!recorded.signed);
            if *use_bound {
                prop_assert_eq!(&recorded.key_status, &KeyStatus::BoundTo("bound-peer".to_owned()));
            } else {
                prop_assert_eq!(&recorded.key_status, &KeyStatus::Unbound);
            }
            expected_prev = recorded.digest();
        }

        let n = events_spec.len();
        prop_assert_eq!(gate.log().len(), n);
        prop_assert!(gate.log().verify_chain().is_ok());

        let counts = gate.log().counts();
        prop_assert_eq!(counts.len(), REASON_CLASSES.len());
        let total_counted: u64 = counts.values().sum();
        prop_assert_eq!(total_counted, n as u64);
        prop_assert_eq!(counts.get("unsigned").copied(), Some(n as u64));

        let tail = gate.log().events_since(since_offset);
        let expected_tail_len = n.saturating_sub(since_offset as usize);
        prop_assert_eq!(tail.len(), expected_tail_len);

        let snap = gate.snapshot();
        prop_assert_eq!(snap.total_rejections, n);
        prop_assert_eq!(snap.unsigned_rejections, n);
        prop_assert_eq!(snap.unbound_key_rejections, expected_unbound);
        prop_assert_eq!(snap.digest_mismatch_rejections, expected_mismatch);
        prop_assert_eq!(snap.head_digest, gate.log().head());
        prop_assert_eq!(snap.first_observed_at, events_spec.first().map(|e| e.6));
        prop_assert_eq!(snap.last_observed_at, events_spec.last().map(|e| e.6));

        // Tampering sequence or prev breaks verify_chain.
        let mut bad_seq = gate.log().events().to_vec();
        bad_seq[0].sequence = 999;
        prop_assert_eq!(verify_chain(&bad_seq), Err(ChainError::Sequence(0)));

        let mut bad_link = gate.log().events().to_vec();
        bad_link[0].prev[0] ^= 0x01;
        prop_assert_eq!(verify_chain(&bad_link), Err(ChainError::Link(0)));
    }

    #[test]
    fn prop_exporter_hook_mirrors_log_and_disable_is_outcome_neutral(
        key in any::<[u8; 32]>(),
        event_id_a in any::<[u8; 32]>(),
        event_id_b in any::<[u8; 32]>(),
        path in arb_ingress_path(),
    ) {
        let mut gate = ObservedGate::new(
            Vec::new(),
            FreshnessWindow {
                max_age: 100,
                max_future_skew: 10,
            },
        );
        let seen = Arc::new(Mutex::new(Vec::new()));
        gate.enable_export(Box::new(RecordingExporter {
            seen: Arc::clone(&seen),
        }));
        prop_assert!(gate.export_enabled());

        let env_a = unsigned_envelope(
            "p1".to_owned(),
            key,
            "s1".to_owned(),
            vec![1, 2, 3],
            false,
            event_id_a,
            50,
        );
        prop_assert_eq!(gate.admit(path, &env_a, 50), Err(RejectReason::Unsigned));

        let removed = gate.disable_export();
        prop_assert!(removed.is_some());
        prop_assert!(!gate.export_enabled());

        let env_b = unsigned_envelope(
            "p2".to_owned(),
            key,
            "s2".to_owned(),
            vec![4, 5, 6],
            false,
            event_id_b,
            60,
        );
        prop_assert_eq!(gate.admit(path, &env_b, 60), Err(RejectReason::Unsigned));
        prop_assert_eq!(gate.log().len(), 2);
        prop_assert!(gate.log().verify_chain().is_ok());

        if let Ok(guard) = seen.lock() {
            prop_assert_eq!(guard.len(), 1);
            prop_assert_eq!(&guard[0], &gate.log().events()[0]);
        } else {
            return Err(TestCaseError::fail("exporter mutex poisoned"));
        }
    }
}
