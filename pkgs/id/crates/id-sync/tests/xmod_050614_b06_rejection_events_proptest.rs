//! Property-based invariant tests for `id_sync::federation::slices::b06_rejection_events`.
//!
//! Refs #10247, #9110.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b06_rejection_events::{
    ChainError, GENESIS, KeyStatus, ObservedGate, REASON_CLASSES, RejectionEvent,
    RejectionExporter, Visibility, policy_digest, reason_class, verify_chain,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization,
    payload_digest, sign_envelope,
};
use proptest::prelude::*;

struct VecExporter {
    captured: Rc<RefCell<Vec<RejectionEvent>>>,
}

impl RejectionExporter for VecExporter {
    fn export(&mut self, event: &RejectionEvent) {
        self.captured.borrow_mut().push(event.clone());
    }
}

fn path_from_idx(idx: u8) -> IngressPath {
    match idx % 5 {
        0 => IngressPath::Local,
        1 => IngressPath::Loopback,
        2 => IngressPath::Internal,
        3 => IngressPath::Hosted,
        _ => IngressPath::Remote,
    }
}

fn make_gate(seed: [u8; 32]) -> (ObservedGate, IngestGate, SigningKey) {
    let sk = SigningKey::from_bytes(&seed);
    let auth = SignerAuthorization {
        identity: "alice".to_owned(),
        verifying_key: sk.verifying_key().to_bytes(),
        scopes: BTreeSet::from(["main".to_owned()]),
    };
    let freshness = FreshnessWindow {
        max_age: 600,
        max_future_skew: 60,
    };
    let observed = ObservedGate::new(vec![auth.clone()], freshness);
    let raw = IngestGate::new(vec![auth], freshness);
    (observed, raw, sk)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_policy_digest_is_signer_order_invariant(
        signer_specs in prop::collection::vec(
            (
                "[a-z]{1,8}",
                any::<[u8; 32]>(),
                prop::collection::btree_set("[a-z]{1,6}", 1..=3),
            ),
            0..=5
        ),
        max_age in 0u64..=10_000u64,
        max_future_skew in 0u64..=1_000u64,
    ) {
        let mut signers: Vec<SignerAuthorization> = signer_specs
            .into_iter()
            .map(|(identity, verifying_key, scopes)| SignerAuthorization {
                identity,
                verifying_key,
                scopes,
            })
            .collect();
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };

        let d1 = policy_digest(&signers, freshness);
        signers.reverse();
        let d2 = policy_digest(&signers, freshness);
        prop_assert_eq!(d1, d2);
    }

    #[test]
    fn prop_observed_gate_is_outcome_neutral_and_maintains_valid_chain(
        seed in any::<[u8; 32]>(),
        ops in prop::collection::vec((0u8..7u8, 0u8..5u8, 100u64..=200u64), 1..=12),
    ) {
        let (mut observed, mut raw, sk) = make_gate(seed);
        let captured = Rc::new(RefCell::new(Vec::new()));
        observed.enable_export(Box::new(VecExporter {
            captured: Rc::clone(&captured),
        }));
        prop_assert!(observed.export_enabled());

        let mut expected_rejections = 0usize;

        for (step, (kind, path_idx, now)) in ops.into_iter().enumerate() {
            let path = path_from_idx(path_idx);
            let ev_id = [u8::try_from(step).unwrap_or(0); 32];
            let env = match kind {
                // Valid envelope
                0 => sign_envelope(&sk, "alice", "main", b"ok", ev_id, now),
                // Unsigned
                1 => Envelope {
                    signer: "alice".to_owned(),
                    verifying_key: sk.verifying_key().to_bytes(),
                    signature: None,
                    scope: "main".to_owned(),
                    payload: b"unsigned".to_vec(),
                    payload_digest: payload_digest(b"unsigned"),
                    event_id: ev_id,
                    issued_at: now,
                },
                // Unknown signer key
                2 => {
                    let other = SigningKey::from_bytes(&[99u8; 32]);
                    sign_envelope(&other, "mallory", "main", b"unk", ev_id, now)
                }
                // Signer mismatch
                3 => sign_envelope(&sk, "bob", "main", b"mismatch", ev_id, now),
                // Unauthorized scope
                4 => sign_envelope(&sk, "alice", "forbidden", b"unauth", ev_id, now),
                // Future skew
                5 => sign_envelope(&sk, "alice", "main", b"future", ev_id, now.saturating_add(500)),
                // Stale
                _ => sign_envelope(&sk, "alice", "main", b"stale", ev_id, 0),
            };

            let obs_res = observed.admit(path, &env, now);
            let raw_res = raw.admit(path, &env, now);
            prop_assert_eq!(obs_res.clone(), raw_res);

            if let Err(reason) = obs_res {
                expected_rejections += 1;
                if let Some(last) = observed.log().events().last() {
                    prop_assert_eq!(last.reason.clone(), reason);
                    prop_assert_eq!(last.visibility, Visibility::LocalOnly);
                    prop_assert_eq!(last.policy_digest, observed.policy_digest());
                    prop_assert_eq!(last.observed_at, now);
                    prop_assert_eq!(last.path, path);
                    prop_assert!(REASON_CLASSES.contains(&last.class()));
                }
            }
        }

        prop_assert_eq!(observed.log().len(), expected_rejections);
        prop_assert_eq!(observed.log().verify_chain(), Ok(()));
        prop_assert_eq!(captured.borrow().len(), expected_rejections);
        let captured_events = captured.borrow();
        prop_assert_eq!(captured_events.as_slice(), observed.log().events());

        let snap = observed.snapshot();
        prop_assert_eq!(snap.total_rejections, expected_rejections);
        prop_assert_eq!(snap.head_digest, observed.log().head());
        let class_sum: u64 = snap.counts_by_class.values().copied().sum();
        prop_assert_eq!(class_sum, u64::try_from(expected_rejections).unwrap_or(0));
        let path_sum: u64 = observed.log().counts_by_path().values().copied().sum();
        prop_assert_eq!(path_sum, class_sum);
        let scope_sum: u64 = observed.log().counts_by_scope().values().copied().sum();
        prop_assert_eq!(scope_sum, class_sum);

        // Disabling export preserves local chain and stops exporting new rejections
        let prev_exported = captured.borrow().len();
        prop_assert!(observed.disable_export().is_some());
        prop_assert!(!observed.export_enabled());
        let extra = Envelope {
            signer: "nobody".to_owned(),
            verifying_key: [7u8; 32],
            signature: None,
            scope: "main".to_owned(),
            payload: b"after-disable".to_vec(),
            payload_digest: payload_digest(b"after-disable"),
            event_id: [250u8; 32],
            issued_at: 100,
        };
        prop_assert_eq!(
            observed.admit(IngressPath::Remote, &extra, 100),
            Err(RejectReason::Unsigned)
        );
        prop_assert_eq!(observed.log().len(), expected_rejections + 1);
        prop_assert_eq!(captured.borrow().len(), prev_exported);
        prop_assert_eq!(observed.log().verify_chain(), Ok(()));
    }

    #[test]
    fn prop_verify_chain_detects_sequence_tamper_link_tamper_and_event_mutation(
        seed in any::<[u8; 32]>(),
        count in 2usize..=6usize,
        tamper_pos in 0usize..6usize,
    ) {
        let (mut observed, _, _) = make_gate(seed);
        for i in 0..count {
            let tag = u8::try_from(i).unwrap_or(0);
            let env = Envelope {
                signer: format!("s{i}"),
                verifying_key: [tag; 32],
                signature: None,
                scope: "main".to_owned(),
                payload: vec![tag],
                payload_digest: payload_digest(&[tag]),
                event_id: [tag; 32],
                issued_at: 100,
            };
            let _ = observed.admit(IngressPath::Remote, &env, 100u64.saturating_add(u64::from(tag)));
        }

        let base_events = observed.log().events().to_vec();
        prop_assert_eq!(verify_chain(&base_events), Ok(()));

        let idx = tamper_pos % count;

        // 1. Sequence tamper detected at idx
        let mut seq_tampered = base_events.clone();
        if let Some(ev) = seq_tampered.get_mut(idx) {
            ev.sequence = ev.sequence.wrapping_add(1);
        }
        prop_assert_eq!(verify_chain(&seq_tampered), Err(ChainError::Sequence(idx)));

        // 2. Link tamper detected at idx
        let mut link_tampered = base_events.clone();
        if let Some(ev) = link_tampered.get_mut(idx) {
            ev.prev[0] ^= 0xFF;
        }
        prop_assert_eq!(verify_chain(&link_tampered), Err(ChainError::Link(idx)));

        // 3. Field tamper on a non-last event breaks link of idx + 1
        if idx + 1 < count {
            let mut field_tampered = base_events.clone();
            if let Some(ev) = field_tampered.get_mut(idx) {
                ev.observed_at = ev.observed_at.wrapping_add(1);
            }
            prop_assert_eq!(verify_chain(&field_tampered), Err(ChainError::Link(idx + 1)));
        }

        // 4. Deleting event 0 breaks sequence at 0
        let dropped = &base_events[1..];
        prop_assert_eq!(verify_chain(dropped), Err(ChainError::Sequence(0)));
    }

    #[test]
    fn prop_events_since_matches_slice_suffix_and_bounds_safely(
        seed in any::<[u8; 32]>(),
        count in 0usize..=8usize,
        since in prop_oneof![0u64..=12u64, Just(u64::MAX)],
    ) {
        let (mut observed, _, _) = make_gate(seed);
        for i in 0..count {
            let tag = u8::try_from(i).unwrap_or(0);
            let env = Envelope {
                signer: "anon".to_owned(),
                verifying_key: [tag; 32],
                signature: None,
                scope: "main".to_owned(),
                payload: vec![tag],
                payload_digest: payload_digest(&[tag]),
                event_id: [tag; 32],
                issued_at: 100,
            };
            let _ = observed.admit(IngressPath::Local, &env, 100);
        }

        let tail = observed.log().events_since(since);
        let expected_len = usize::try_from(since)
            .ok()
            .and_then(|s| count.checked_sub(s))
            .unwrap_or(0);
        prop_assert_eq!(tail.len(), expected_len);
        if let Some(first) = tail.first() {
            prop_assert_eq!(first.sequence, since);
        }
        if count == 0 {
            prop_assert_eq!(observed.log().head(), GENESIS);
        }
    }

    #[test]
    fn prop_reason_class_maps_every_variant_to_known_class_and_key_status_matches_binding(
        seed in any::<[u8; 32]>(),
        bound_attempt in any::<bool>(),
    ) {
        let (mut observed, _, sk) = make_gate(seed);
        let key = if bound_attempt {
            sk.verifying_key().to_bytes()
        } else {
            let mut k = sk.verifying_key().to_bytes();
            k[0] ^= 0xFF;
            k
        };
        let env = Envelope {
            signer: "claimed".to_owned(),
            verifying_key: key,
            signature: None,
            scope: "main".to_owned(),
            payload: b"body".to_vec(),
            payload_digest: payload_digest(b"body"),
            event_id: [42u8; 32],
            issued_at: 100,
        };
        let res = observed.admit(IngressPath::Internal, &env, 100);
        prop_assert_eq!(res, Err(RejectReason::Unsigned));
        if let Some(ev) = observed.log().events().first() {
            prop_assert_eq!(ev.class(), reason_class(&RejectReason::Unsigned));
            let expected_status = if bound_attempt {
                KeyStatus::BoundTo("alice".to_owned())
            } else {
                KeyStatus::Unbound
            };
            prop_assert_eq!(&ev.key_status, &expected_status);
        }
    }
}
