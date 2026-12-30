//! Property-based audit tests for `federation::slices::b06_rejection_events`
//! (Refs #10247, Refs #4406).
//!
//! Verifies order-invariant policy digests, ambiguous key binding detection,
//! hash-chained rejection log integrity and tamper detection, per-class/path/
//! scope counts and snapshots, `events_since` slicing, optional exporter
//! toggling without outcome interference, and clean admission non-logging.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b06_rejection_events::{
    ChainError, GENESIS, KeyStatus, ObservedGate, REASON_CLASSES, RejectionEvent,
    RejectionExporter, Visibility, has_ambiguous_key_bindings, policy_digest, verify_chain,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, FreshnessWindow, IngressPath, RejectReason, SignerAuthorization, payload_digest,
};
use proptest::prelude::*;

fn make_key(seed: [u8; 32]) -> (SigningKey, [u8; 32]) {
    let sk = SigningKey::from_bytes(&seed);
    let vk = sk.verifying_key().to_bytes();
    (sk, vk)
}

fn bumped_seed(mut seed: [u8; 32], bump: u8) -> [u8; 32] {
    if let Some(first) = seed.first_mut() {
        *first = first.wrapping_add(bump);
    }
    seed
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

fn sign_envelope(
    sk: &SigningKey,
    signer: &str,
    scope: &str,
    event_id: [u8; 32],
    issued_at: u64,
    payload: Vec<u8>,
) -> Envelope {
    let mut env = Envelope {
        signer: String::from(signer),
        verifying_key: sk.verifying_key().to_bytes(),
        signature: None,
        scope: String::from(scope),
        payload_digest: payload_digest(&payload),
        payload,
        event_id,
        issued_at,
    };
    let sig = sk.sign(&env.preimage()).to_bytes();
    env.signature = Some(sig);
    env
}

struct VecExporter {
    seen: Arc<Mutex<Vec<u64>>>,
}

impl RejectionExporter for VecExporter {
    fn export(&mut self, event: &RejectionEvent) {
        if let Ok(mut guard) = self.seen.lock() {
            guard.push(event.sequence);
        }
    }
}

proptest! {
    #[test]
    fn prop_policy_digest_is_order_invariant_across_signers(
        seed in any::<[u8; 32]>(),
        max_age in any::<u64>(),
        max_future_skew in any::<u64>(),
    ) {
        let (_, k1) = make_key(seed);
        let (_, k2) = make_key(bumped_seed(seed, 1));
        let (_, k3) = make_key(bumped_seed(seed, 2));

        let mut s1_scopes = BTreeSet::new();
        s1_scopes.insert(String::from("world.write"));
        let mut s2_scopes = BTreeSet::new();
        s2_scopes.insert(String::from("world.read"));
        s2_scopes.insert(String::from("world.write"));

        let list_a = vec![
            SignerAuthorization {
                identity: String::from("alice"),
                verifying_key: k1,
                scopes: s1_scopes.clone(),
            },
            SignerAuthorization {
                identity: String::from("bob"),
                verifying_key: k2,
                scopes: s2_scopes.clone(),
            },
            SignerAuthorization {
                identity: String::from("carol"),
                verifying_key: k3,
                scopes: BTreeSet::new(),
            },
        ];
        let mut list_b = list_a.clone();
        list_b.reverse();

        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        prop_assert_eq!(policy_digest(&list_a, window), policy_digest(&list_b, window));
    }

    #[test]
    fn prop_has_ambiguous_key_bindings_detects_conflicting_identities_only(
        seed in any::<[u8; 32]>(),
    ) {
        let (_, k1) = make_key(seed);
        let (_, k2) = make_key(bumped_seed(seed, 1));

        let distinct = vec![
            SignerAuthorization {
                identity: String::from("alice"),
                verifying_key: k1,
                scopes: BTreeSet::new(),
            },
            SignerAuthorization {
                identity: String::from("bob"),
                verifying_key: k2,
                scopes: BTreeSet::new(),
            },
        ];
        prop_assert!(!has_ambiguous_key_bindings(&distinct));

        let same_identity_dup = vec![
            SignerAuthorization {
                identity: String::from("alice"),
                verifying_key: k1,
                scopes: BTreeSet::new(),
            },
            SignerAuthorization {
                identity: String::from("alice"),
                verifying_key: k1,
                scopes: BTreeSet::new(),
            },
        ];
        prop_assert!(!has_ambiguous_key_bindings(&same_identity_dup));

        let conflicting = vec![
            SignerAuthorization {
                identity: String::from("alice"),
                verifying_key: k1,
                scopes: BTreeSet::new(),
            },
            SignerAuthorization {
                identity: String::from("mallory"),
                verifying_key: k1,
                scopes: BTreeSet::new(),
            },
        ];
        prop_assert!(has_ambiguous_key_bindings(&conflicting));
    }

    #[test]
    fn prop_observed_gate_chains_refusals_and_detects_sequence_or_link_tampering(
        seed in any::<[u8; 32]>(),
        paths in prop::collection::vec(arb_path(), 1..6),
        now in 100u64..10_000u64,
    ) {
        let (_, bound_vk) = make_key(seed);
        let mut scopes = BTreeSet::new();
        scopes.insert(String::from("sync"));

        let mut gate = ObservedGate::new(
            vec![SignerAuthorization {
                identity: String::from("alice"),
                verifying_key: bound_vk,
                scopes,
            }],
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 10,
            },
        );
        prop_assert_eq!(gate.log().head(), GENESIS);
        prop_assert!(gate.log().verify_chain().is_ok());

        for (idx, path) in paths.iter().copied().enumerate() {
            let bump = u8::try_from(idx.saturating_add(1)).unwrap_or(1);
            let env = Envelope {
                signer: String::from("alice"),
                verifying_key: bound_vk,
                signature: None,
                scope: String::from("sync"),
                payload: vec![bump],
                payload_digest: payload_digest(&[bump]),
                event_id: [bump; 32],
                issued_at: now,
            };
            let res = gate.admit(path, &env, now.saturating_add(u64::from(bump)));
            prop_assert_eq!(res, Err(RejectReason::Unsigned));
        }

        prop_assert_eq!(gate.log().len(), paths.len());
        prop_assert!(gate.log().verify_chain().is_ok());
        for ev in gate.log().events() {
            prop_assert_eq!(ev.visibility, Visibility::LocalOnly);
            prop_assert_eq!(&ev.key_status, &KeyStatus::BoundTo(String::from("alice")));
            prop_assert_eq!(ev.policy_digest, gate.policy_digest());
        }

        let mut bad_seq = gate.log().events().to_vec();
        if let Some(first) = bad_seq.first_mut() {
            first.sequence = 999;
        }
        prop_assert_eq!(verify_chain(&bad_seq), Err(ChainError::Sequence(0)));

        let mut bad_link = gate.log().events().to_vec();
        if let Some(first) = bad_link.first_mut() {
            first.prev[0] ^= 0xFF;
        }
        prop_assert_eq!(verify_chain(&bad_link), Err(ChainError::Link(0)));
    }

    #[test]
    fn prop_counts_and_snapshot_match_refusal_classes_paths_and_scopes(
        seed in any::<[u8; 32]>(),
        path in arb_path(),
        now in 100u64..10_000u64,
    ) {
        let (_, unknown_vk) = make_key(seed);
        let mut gate = ObservedGate::new(
            Vec::new(),
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 10,
            },
        );

        let env_unsigned = Envelope {
            signer: String::from("anon"),
            verifying_key: unknown_vk,
            signature: None,
            scope: String::from("scope-a"),
            payload: vec![1, 2, 3],
            payload_digest: [9u8; 32],
            event_id: [1u8; 32],
            issued_at: now,
        };
        prop_assert_eq!(gate.admit(path, &env_unsigned, now), Err(RejectReason::Unsigned));

        let env_unknown = Envelope {
            signer: String::from("ghost"),
            verifying_key: unknown_vk,
            signature: Some([7u8; 64]),
            scope: String::from("scope-b"),
            payload: vec![4, 5],
            payload_digest: payload_digest(&[4, 5]),
            event_id: [2u8; 32],
            issued_at: now,
        };
        prop_assert_eq!(
            gate.admit(path, &env_unknown, now.saturating_add(5)),
            Err(RejectReason::UnknownSigner)
        );

        let snap = gate.snapshot();
        prop_assert_eq!(snap.total_rejections, 2);
        prop_assert_eq!(snap.distinct_signers, 2);
        prop_assert_eq!(snap.distinct_scopes, 2);
        prop_assert_eq!(snap.unbound_key_rejections, 2);
        prop_assert_eq!(snap.unsigned_rejections, 1);
        prop_assert_eq!(snap.digest_mismatch_rejections, 1);
        prop_assert_eq!(snap.first_observed_at, Some(now));
        prop_assert_eq!(snap.last_observed_at, Some(now.saturating_add(5)));
        prop_assert_eq!(snap.head_digest, gate.log().head());
        prop_assert_eq!(snap.counts_by_class.len(), REASON_CLASSES.len());
        prop_assert_eq!(snap.counts_by_class.get("unsigned").copied(), Some(1));
        prop_assert_eq!(snap.counts_by_class.get("unknown_signer").copied(), Some(1));
        prop_assert_eq!(gate.log().counts_by_path().get(path.as_str()).copied(), Some(2));
        prop_assert_eq!(gate.log().counts_by_scope().get("scope-a").copied(), Some(1));
        prop_assert_eq!(gate.log().counts_by_scope().get("scope-b").copied(), Some(1));
    }

    #[test]
    fn prop_events_since_returns_exact_tail_and_handles_out_of_bounds(
        count in 0usize..8usize,
        since in 0u64..12u64,
    ) {
        let mut gate = ObservedGate::new(
            Vec::new(),
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 10,
            },
        );
        for i in 0..count {
            let b = u8::try_from(i.saturating_add(1)).unwrap_or(1);
            let env = Envelope {
                signer: String::from("s"),
                verifying_key: [b; 32],
                signature: None,
                scope: String::from("sc"),
                payload: vec![b],
                payload_digest: payload_digest(&[b]),
                event_id: [b; 32],
                issued_at: 100,
            };
            let _ = gate.admit(IngressPath::Remote, &env, 100);
        }
        let tail = gate.log().events_since(since);
        let since_usize = usize::try_from(since).unwrap_or(usize::MAX);
        let expected_len = count.saturating_sub(since_usize);
        prop_assert_eq!(tail.len(), expected_len);
        prop_assert!(gate.log().events_since(u64::MAX).is_empty());
    }

    #[test]
    fn prop_exporter_toggle_observes_only_while_enabled_without_changing_outcome(
        seed in any::<[u8; 32]>(),
    ) {
        let (_, vk) = make_key(seed);
        let mut gate = ObservedGate::new(
            Vec::new(),
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 10,
            },
        );
        prop_assert!(!gate.export_enabled());

        let env = Envelope {
            signer: String::from("s"),
            verifying_key: vk,
            signature: None,
            scope: String::from("sc"),
            payload: vec![1],
            payload_digest: payload_digest(&[1]),
            event_id: [1u8; 32],
            issued_at: 100,
        };
        prop_assert_eq!(gate.admit(IngressPath::Local, &env, 100), Err(RejectReason::Unsigned));

        let seen = Arc::new(Mutex::new(Vec::new()));
        gate.enable_export(Box::new(VecExporter {
            seen: Arc::clone(&seen),
        }));
        prop_assert!(gate.export_enabled());
        prop_assert_eq!(gate.admit(IngressPath::Local, &env, 101), Err(RejectReason::Unsigned));

        let _ = gate.disable_export();
        prop_assert!(!gate.export_enabled());
        prop_assert_eq!(gate.admit(IngressPath::Local, &env, 102), Err(RejectReason::Unsigned));

        prop_assert_eq!(gate.log().len(), 3);
        if let Ok(guard) = seen.lock() {
            prop_assert_eq!(guard.as_slice(), &[1u64]);
        }
    }

    #[test]
    fn prop_admitted_envelopes_do_not_append_to_rejection_log(
        seed in any::<[u8; 32]>(),
        path in arb_path(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        now in 100u64..10_000u64,
    ) {
        let (sk, vk) = make_key(seed);
        let mut scopes = BTreeSet::new();
        scopes.insert(String::from("sync"));

        let mut gate = ObservedGate::new(
            vec![SignerAuthorization {
                identity: String::from("alice"),
                verifying_key: vk,
                scopes,
            }],
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 10,
            },
        );
        let env = sign_envelope(&sk, "alice", "sync", [42u8; 32], now, payload);
        prop_assert!(gate.admit(path, &env, now).is_ok());
        prop_assert!(gate.log().is_empty());
        prop_assert_eq!(gate.log().head(), GENESIS);
    }
}
