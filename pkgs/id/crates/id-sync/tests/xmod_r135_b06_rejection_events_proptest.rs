//! Property-based tests for `federation::slices::b06_rejection_events` (B06, #10247).
//!
//! Covers hash-chained `ObservedGate` rejection logging and tamper detection,
//! `RejectionLogSnapshot` counter conservation across classes/paths/scopes,
//! and order-insensitive `policy_digest` determinism.

use std::collections::BTreeSet;

use id_sync::federation::slices::b06_rejection_events::{
    ChainError, GENESIS, ObservedGate, REASON_CLASSES, Visibility, policy_digest, verify_chain,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, FreshnessWindow, IngressPath, SignerAuthorization, payload_digest,
};
use proptest::prelude::*;

fn path_strategy() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

proptest! {
    #[test]
    fn observed_gate_hash_chain_and_tamper_detection(
        specs in prop::collection::vec(
            (
                path_strategy(),
                "[a-z]{1,8}",
                "[a-z]{1,8}",
                any::<[u8; 32]>(),
                prop::collection::vec(any::<u8>(), 0..=16),
                any::<bool>(),
                0u64..=100,
            ),
            1..=6,
        ),
        since_offset in 0usize..=8,
    ) {
        let mut gate = ObservedGate::new(
            Vec::new(),
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 5,
            },
        );
        prop_assert!(gate.log().is_empty());
        prop_assert_eq!(gate.log().head(), GENESIS);

        let mut now = 100u64;
        for (idx, (path, signer, scope, event_id, payload, bad_digest, delta)) in
            specs.into_iter().enumerate()
        {
            now = now.saturating_add(delta);
            let presented = payload_digest(&payload);
            let declared = if bad_digest {
                let mut d = presented;
                d[0] ^= 0x01;
                d
            } else {
                presented
            };
            let env = Envelope {
                signer,
                verifying_key: [(idx as u8) + 1; 32],
                signature: None,
                scope,
                payload,
                payload_digest: declared,
                event_id,
                issued_at: now,
            };
            prop_assert!(gate.admit(path, &env, now).is_err());
        }

        let log = gate.log();
        let len = log.len();
        prop_assert_eq!(gate.gate().admitted_count(), 0);
        prop_assert_eq!(log.verify_chain(), Ok(()));
        prop_assert_eq!(log.events_since(since_offset as u64).len(), len.saturating_sub(since_offset));

        for event in log.events() {
            prop_assert_eq!(event.visibility, Visibility::LocalOnly);
            prop_assert_eq!(event.policy_digest, gate.policy_digest());
        }
        if let Some(last) = log.events().last() {
            prop_assert_eq!(log.head(), last.digest());
        }

        // Tampering with sequence at index 0 is caught as ChainError::Sequence(0).
        let mut bad_seq = log.events().to_vec();
        bad_seq[0].sequence = 99;
        prop_assert_eq!(verify_chain(&bad_seq), Err(ChainError::Sequence(0)));

        // Tampering with prev at index 0 is caught as ChainError::Link(0).
        let mut bad_prev = log.events().to_vec();
        bad_prev[0].prev[0] ^= 0xff;
        prop_assert_eq!(verify_chain(&bad_prev), Err(ChainError::Link(0)));

        // Tampering with observed_at on event 0 breaks the link to event 1 when len >= 2.
        if len >= 2 {
            let mut bad_link = log.events().to_vec();
            bad_link[0].observed_at = bad_link[0].observed_at.wrapping_add(1);
            prop_assert_eq!(verify_chain(&bad_link), Err(ChainError::Link(1)));
        }
    }

    #[test]
    fn rejection_log_snapshot_and_counter_conservation(
        bound_key in any::<[u8; 32]>(),
        items in prop::collection::vec(
            (
                path_strategy(),
                prop_oneof![Just("alpha"), Just("beta")],
                prop_oneof![Just("s1"), Just("s2")],
                any::<bool>(),
                any::<bool>(),
            ),
            1..=8,
        ),
    ) {
        let signers = vec![SignerAuthorization {
            identity: "alpha".to_owned(),
            verifying_key: bound_key,
            scopes: BTreeSet::from(["s1".to_owned()]),
        }];
        let mut gate = ObservedGate::new(
            signers,
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 5,
            },
        );

        for (idx, (path, signer, scope, use_bound, mismatch_digest)) in items.into_iter().enumerate() {
            let key = if use_bound {
                bound_key
            } else {
                let mut k = bound_key;
                k[0] ^= 0xff;
                k
            };
            let payload = vec![idx as u8; 4];
            let mut declared = payload_digest(&payload);
            if mismatch_digest {
                declared[0] ^= 0x01;
            }
            let env = Envelope {
                signer: signer.to_owned(),
                verifying_key: key,
                signature: None,
                scope: scope.to_owned(),
                payload,
                payload_digest: declared,
                event_id: [(idx as u8) + 1; 32],
                issued_at: 100,
            };
            prop_assert!(gate.admit(path, &env, 100 + idx as u64).is_err());
        }

        let snap = gate.snapshot();
        let log = gate.log();
        prop_assert_eq!(snap.total_rejections, log.len());
        prop_assert_eq!(snap.head_digest, log.head());
        prop_assert_eq!(snap.counts_by_class.len(), REASON_CLASSES.len());

        let class_sum: u64 = snap.counts_by_class.values().sum();
        prop_assert_eq!(class_sum, snap.total_rejections as u64);

        let path_sum: u64 = log.counts_by_path().values().sum();
        prop_assert_eq!(path_sum, snap.total_rejections as u64);

        let scope_sum: u64 = log.counts_by_scope().values().sum();
        prop_assert_eq!(scope_sum, snap.total_rejections as u64);

        prop_assert_eq!(snap.unsigned_rejections, snap.total_rejections);
        prop_assert!(snap.unbound_key_rejections <= snap.total_rejections);
        prop_assert!(snap.digest_mismatch_rejections <= snap.total_rejections);
        prop_assert_eq!(snap.first_observed_at, Some(100));
        prop_assert_eq!(snap.last_observed_at, Some(100 + (snap.total_rejections as u64) - 1));
    }

    #[test]
    fn policy_digest_order_invariance_and_freshness_sensitivity(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        max_age in 1u64..=10_000,
        max_future_skew in 0u64..=5_000,
    ) {
        let signers = vec![
            SignerAuthorization {
                identity: "node-a".to_owned(),
                verifying_key: key_a,
                scopes: BTreeSet::from(["global".to_owned()]),
            },
            SignerAuthorization {
                identity: "node-b".to_owned(),
                verifying_key: key_b,
                scopes: BTreeSet::from(["global".to_owned(), "ops".to_owned()]),
            },
        ];
        let mut reversed = signers.clone();
        reversed.reverse();

        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let d1 = policy_digest(&signers, freshness);
        let d2 = policy_digest(&reversed, freshness);
        prop_assert_eq!(d1, d2);

        let d_age = policy_digest(
            &signers,
            FreshnessWindow {
                max_age: max_age.wrapping_add(1),
                max_future_skew,
            },
        );
        prop_assert_ne!(d1, d_age);

        let d_skew = policy_digest(
            &signers,
            FreshnessWindow {
                max_age,
                max_future_skew: max_future_skew.wrapping_add(1),
            },
        );
        prop_assert_ne!(d1, d_skew);
    }
}
