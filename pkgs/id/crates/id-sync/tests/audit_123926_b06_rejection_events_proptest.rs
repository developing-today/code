//! Property-based audit tests for `id_sync::federation::slices::b06_rejection_events`.
//!
//! Producer batch: `id-sync-audit-123926-b06-rejection-events-v1`
//! Base SHA: `1a96a967a20f90cba5a394d784551d2b43d36dd1`
//! Refs #10247, Refs #4406, Refs #25105

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b06_rejection_events::{
    ChainError, GENESIS, KeyStatus, ObservedGate, REASON_CLASSES, RejectionEvent,
    RejectionExporter, Visibility, has_ambiguous_key_bindings, policy_digest, reason_class,
    verify_chain,
};
use id_sync::federation::slices::b32_ingest_gate::{
    ED25519_PUBLIC_KEY_LEN, Envelope, EventId, FreshnessWindow, IngressPath, LogicalTime,
    SignerAuthorization, payload_digest, sign_envelope,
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

fn arb_signer_auth() -> impl Strategy<Value = SignerAuthorization> {
    (
        "[a-z]{1,8}",
        any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
        prop::collection::btree_set("scope:[a-z]{1,4}", 1..=3),
    )
        .prop_map(|(identity, verifying_key, scopes)| SignerAuthorization {
            identity,
            verifying_key,
            scopes,
        })
}

fn make_unsigned_envelope(
    signer: &str,
    verifying_key: [u8; ED25519_PUBLIC_KEY_LEN],
    scope: &str,
    event_id: EventId,
    issued_at: LogicalTime,
    payload: Vec<u8>,
    tamper_digest: bool,
) -> Envelope {
    let mut digest = payload_digest(&payload);
    if tamper_digest {
        digest[0] ^= 0xFF;
    }
    Envelope {
        signer: signer.to_owned(),
        verifying_key,
        signature: None,
        scope: scope.to_owned(),
        event_id,
        issued_at,
        payload_digest: digest,
        payload,
    }
}

#[derive(Debug, Default)]
struct RecordingExporter {
    exported: Vec<RejectionEvent>,
}

impl RejectionExporter for RecordingExporter {
    fn export(&mut self, event: &RejectionEvent) {
        self.exported.push(event.clone());
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_policy_digest_is_order_invariant_and_window_sensitive(
        signers in prop::collection::vec(arb_signer_auth(), 0..=6),
        max_age in 1u64..10_000,
        max_future_skew in 0u64..1_000,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut reversed = signers.clone();
        reversed.reverse();

        let d1 = policy_digest(&signers, window);
        let d2 = policy_digest(&reversed, window);
        prop_assert_eq!(d1, d2);

        let alt_window = FreshnessWindow {
            max_age: max_age.wrapping_add(1),
            max_future_skew,
        };
        prop_assert_ne!(d1, policy_digest(&signers, alt_window));
    }

    #[test]
    fn prop_has_ambiguous_key_bindings_flags_only_distinct_identities(
        key_a in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
        key_b in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
        id_a in "[a-z]{1,6}",
        id_b in "[a-z]{1,6}",
    ) {
        let mut scopes = BTreeSet::new();
        scopes.insert("scope:a".to_owned());

        let auth_a = SignerAuthorization {
            identity: id_a.clone(),
            verifying_key: key_a,
            scopes: scopes.clone(),
        };
        let auth_b = SignerAuthorization {
            identity: id_b.clone(),
            verifying_key: key_b,
            scopes,
        };

        // Identical duplicate is never ambiguous.
        prop_assert!(!has_ambiguous_key_bindings(&[auth_a.clone(), auth_a.clone()]));

        // Two entries are ambiguous iff they share a key with distinct identities.
        let expected = key_a == key_b && id_a != id_b;
        prop_assert_eq!(
            has_ambiguous_key_bindings(&[auth_a.clone(), auth_b.clone()]),
            expected
        );
        prop_assert_eq!(has_ambiguous_key_bindings(&[auth_b, auth_a]), expected);
    }

    #[test]
    fn prop_rejection_log_chain_counts_and_snapshot_invariants(
        events in prop::collection::vec(
            (
                arb_ingress_path(),
                "[a-z]{1,5}",
                "scope:[a-d]",
                any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
                any::<EventId>(),
                100u64..200,
                prop::collection::vec(any::<u8>(), 0..=16),
                any::<bool>(),
            ),
            1..=12,
        ),
    ) {
        let window = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut gate = ObservedGate::new(Vec::new(), window);

        for (idx, (path, signer, scope, key, event_id, now, payload, tamper)) in
            events.iter().enumerate()
        {
            let env = make_unsigned_envelope(
                signer,
                *key,
                scope,
                *event_id,
                *now,
                payload.clone(),
                *tamper,
            );
            let outcome = gate.admit(*path, &env, *now);
            prop_assert!(outcome.is_err());

            let recorded = &gate.log().events()[idx];
            prop_assert_eq!(recorded.sequence, idx as u64);
            prop_assert_eq!(recorded.visibility, Visibility::LocalOnly);
            prop_assert_eq!(recorded.policy_digest, gate.policy_digest());
            prop_assert_eq!(&recorded.key_status, &KeyStatus::Unbound);
            prop_assert!(REASON_CLASSES.contains(&reason_class(&recorded.reason)));
            prop_assert_eq!(recorded.class(), reason_class(&recorded.reason));
        }

        prop_assert_eq!(gate.log().verify_chain(), Ok(()));

        let snap = gate.snapshot();
        let total = events.len() as u64;
        prop_assert_eq!(snap.total_rejections, usize::try_from(total).unwrap_or(usize::MAX));
        prop_assert_eq!(snap.head_digest, gate.log().head());
        prop_assert_ne!(snap.head_digest, GENESIS);
        prop_assert_eq!(snap.counts_by_class.len(), REASON_CLASSES.len());
        prop_assert_eq!(snap.counts_by_class.values().sum::<u64>(), total);
        prop_assert_eq!(gate.log().counts_by_path().values().sum::<u64>(), total);
        prop_assert_eq!(gate.log().counts_by_scope().values().sum::<u64>(), total);
        prop_assert_eq!(snap.first_observed_at, Some(events[0].5));
        prop_assert_eq!(snap.last_observed_at, Some(events[events.len() - 1].5));

        for cutoff in 0..=(events.len() as u64 + 1) {
            let expected_len = events.len().saturating_sub(cutoff as usize);
            prop_assert_eq!(gate.log().events_since(cutoff).len(), expected_len);
        }
    }

    #[test]
    fn prop_verify_chain_detects_sequence_gap_and_tampering(
        count in 2usize..=8,
        gap_idx in 0usize..8,
        tamper_idx in 0usize..7,
    ) {
        let window = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut gate = ObservedGate::new(Vec::new(), window);

        for i in 0..count {
            let mut event_id = [0u8; 32];
            event_id[0] = i as u8;
            let env = make_unsigned_envelope(
                "alice",
                [i as u8; ED25519_PUBLIC_KEY_LEN],
                "scope:a",
                event_id,
                100 + i as u64,
                vec![i as u8],
                false,
            );
            prop_assert!(gate.admit(IngressPath::Remote, &env, 100 + i as u64).is_err());
        }

        let base_events = gate.log().events().to_vec();
        prop_assert_eq!(verify_chain(&base_events), Ok(()));

        let g_idx = gap_idx % count;
        let mut seq_mutated = base_events.clone();
        seq_mutated[g_idx].sequence = seq_mutated[g_idx].sequence.wrapping_add(1);
        prop_assert_eq!(verify_chain(&seq_mutated), Err(ChainError::Sequence(g_idx)));

        let t_idx = tamper_idx % (count - 1);
        let mut field_mutated = base_events;
        field_mutated[t_idx].claimed_signer.push_str("-tampered");
        prop_assert_eq!(
            verify_chain(&field_mutated),
            Err(ChainError::Link(t_idx + 1))
        );
    }

    #[test]
    fn prop_valid_signed_envelopes_bypass_log_and_exporter_toggles_cleanly(
        seed in any::<[u8; 32]>(),
        event_id_ok in any::<EventId>(),
        event_id_bad1 in any::<EventId>(),
        event_id_bad2 in any::<EventId>(),
        // Production's gate refuses empty payloads as SemanticInvalid
        // (b32_ingest_gate.rs step 4), so the "valid envelope" premise
        // needs a non-empty payload.
        payload in prop::collection::vec(any::<u8>(), 1..=32),
        path in arb_ingress_path(),
    ) {
        prop_assume!(event_id_ok != event_id_bad1 && event_id_bad1 != event_id_bad2);
        let signing_key = SigningKey::from_bytes(&seed);
        let mut scopes = BTreeSet::new();
        scopes.insert("scope:sync".to_owned());

        let auth = SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: signing_key.verifying_key().to_bytes(),
            scopes,
        };
        let window = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut gate = ObservedGate::new(vec![auth], window);
        prop_assert!(!gate.export_enabled());

        gate.enable_export(Box::new(RecordingExporter::default()));
        prop_assert!(gate.export_enabled());

        let valid_env = sign_envelope(
            &signing_key,
            "alice",
            "scope:sync",
            &payload,
            event_id_ok,
            100,
        );
        prop_assert!(gate.admit(path, &valid_env, 100).is_ok());
        prop_assert!(gate.log().is_empty());
        prop_assert_eq!(gate.log().head(), GENESIS);

        let bad_env1 = make_unsigned_envelope(
            "alice",
            signing_key.verifying_key().to_bytes(),
            "scope:sync",
            event_id_bad1,
            100,
            payload.clone(),
            false,
        );
        prop_assert!(gate.admit(path, &bad_env1, 100).is_err());
        prop_assert_eq!(gate.log().len(), 1);
        prop_assert_eq!(
            &gate.log().events()[0].key_status,
            &KeyStatus::BoundTo("alice".to_owned())
        );

        gate.disable_export();
        prop_assert!(!gate.export_enabled());

        let bad_env2 = make_unsigned_envelope(
            "alice",
            signing_key.verifying_key().to_bytes(),
            "scope:sync",
            event_id_bad2,
            101,
            payload,
            false,
        );
        prop_assert!(gate.admit(path, &bad_env2, 101).is_err());
        prop_assert_eq!(gate.log().len(), 2);
        prop_assert_eq!(gate.log().verify_chain(), Ok(()));
    }
}
