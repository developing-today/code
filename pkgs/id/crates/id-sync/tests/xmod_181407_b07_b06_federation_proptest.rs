//! Cross-module property-based tests for `b07_conflict_report` and
//! `b06_rejection_events` (Run 20261224-181407).
//!
//! Covers:
//! - `b07::VersionHeader` canonical encode/decode round-trip with parent sorting
//!   and deduplication, plus rejection of corrupted domain prefixes.
//! - `b07::conflict_key` and both `b06::policy_digest` / `b07::policy_digest`
//!   permutation invariance over unordered inputs.
//! - `b06::ObservedGate` hash-chained rejection log integrity (`verify_chain`),
//!   `Visibility::LocalOnly` enforcement, `reason_class` membership in
//!   `REASON_CLASSES`, and tamper detection (`ChainError::Link` / `Sequence`).
//! - End-to-end `b07::ConflictStore` report-first divergence creation when two
//!   concurrent signed versions share a base parent on the same object.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b06_rejection_events::{
    ChainError, GENESIS, ObservedGate, REASON_CLASSES, Visibility,
    policy_digest as b06_policy_digest, reason_class, verify_chain,
};
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, IngestOutcome, RetentionPolicy, VERSION_DOMAIN, VersionHeader, conflict_key,
    policy_digest as b07_policy_digest,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, FreshnessWindow, IngressPath, SignerAuthorization, payload_digest, sign_envelope,
};
use proptest::prelude::*;

fn arb_id32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

fn make_auth(seed: u8, identity: &str, scope: &str) -> SignerAuthorization {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let mut scopes = BTreeSet::new();
    scopes.insert(scope.to_owned());
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        scopes,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn b07_version_header_roundtrip_canonicalizes_parents_and_conflict_key_is_order_free(
        object_id in arb_id32(),
        resolves in prop::option::of(arb_id32()),
        parents in prop::collection::vec(arb_id32(), 0..6),
        body in prop::collection::vec(any::<u8>(), 0..96),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        let decoded = VersionHeader::decode(&encoded).expect("decode canonical header");

        let expected_parents: Vec<[u8; 32]> = parents
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        prop_assert_eq!(decoded.object_id, object_id);
        prop_assert_eq!(decoded.resolves, resolves);
        prop_assert_eq!(decoded.parents, expected_parents);
        prop_assert_eq!(decoded.body, body);

        // Corrupting the domain prefix fails closed.
        let mut bad = encoded;
        bad[0] ^= 0xff;
        prop_assert_eq!(VersionHeader::decode(&bad), None);
        prop_assert!(!VERSION_DOMAIN.is_empty());

        // `conflict_key` is invariant to input reversal and duplication.
        let mut rev = parents.clone();
        rev.reverse();
        let mut dup = parents.clone();
        dup.extend(parents.iter().copied());
        prop_assert_eq!(conflict_key(&parents), conflict_key(&rev));
        prop_assert_eq!(conflict_key(&parents), conflict_key(&dup));
    }

    #[test]
    fn b06_and_b07_policy_digests_are_permutation_invariant_and_gate_chain_detects_tamper(
        seed_a in 1u8..80,
        seed_b in 81u8..160,
        max_age in 10u64..1_000,
        max_future_skew in 0u64..200,
        retain_for in 10u64..5_000,
        path1 in arb_ingress_path(),
        path2 in arb_ingress_path(),
        ev1 in arb_id32(),
        ev2 in arb_id32(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let auth_a = make_auth(seed_a, "signer-a", "sync");
        let auth_b = make_auth(seed_b, "signer-b", "sync");
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let retention = RetentionPolicy { retain_for };

        let fwd = vec![auth_a.clone(), auth_b.clone()];
        let rev = vec![auth_b, auth_a];

        prop_assert_eq!(
            b06_policy_digest(&fwd, freshness),
            b06_policy_digest(&rev, freshness)
        );
        prop_assert_eq!(
            b07_policy_digest(&fwd, freshness, retention),
            b07_policy_digest(&rev, freshness, retention)
        );

        let mut gate = ObservedGate::new(fwd, freshness);
        prop_assert_eq!(gate.log().head(), GENESIS);

        // Unsigned envelopes are refused on every ingress path and recorded in the chain.
        let unsigned_1 = Envelope {
            signer: "signer-a".to_owned(),
            verifying_key: SigningKey::from_bytes(&[seed_a; 32]).verifying_key().to_bytes(),
            signature: None,
            scope: "sync".to_owned(),
            payload: payload.clone(),
            payload_digest: payload_digest(&payload),
            event_id: ev1,
            issued_at: 500,
        };
        let unsigned_2 = Envelope {
            event_id: ev2,
            ..unsigned_1.clone()
        };

        let r1 = gate.admit(path1, &unsigned_1, 500).expect_err("unsigned rejected");
        let r2 = gate.admit(path2, &unsigned_2, 500).expect_err("unsigned rejected");
        prop_assert!(REASON_CLASSES.contains(&reason_class(&r1)));
        prop_assert!(REASON_CLASSES.contains(&reason_class(&r2)));

        prop_assert_eq!(gate.log().len(), 2);
        prop_assert_ne!(gate.log().head(), GENESIS);
        prop_assert!(gate.log().verify_chain().is_ok());

        for event in gate.log().events() {
            prop_assert_eq!(event.visibility, Visibility::LocalOnly);
        }

        // Tampering with the second event's prev digest breaks chain verification.
        let mut tampered = gate.log().events().to_vec();
        tampered[1].prev[0] ^= 0x01;
        prop_assert!(matches!(verify_chain(&tampered), Err(ChainError::Link { index: 1, .. })), "expected Err(ChainError::Link)");

        // Tampering with sequence breaks chain verification.
        let mut bad_seq = gate.log().events().to_vec();
        bad_seq[0].sequence = 99;
        prop_assert!(matches!(
            verify_chain(&bad_seq),
            Err(ChainError::Sequence { index: 0, .. })
        ), "expected Err(ChainError::Sequence)");
    }

    #[test]
    fn b07_conflict_store_creates_report_on_concurrent_fork_and_isolates_objects(
        seed_a in 1u8..100,
        seed_b in 101u8..200,
        obj_a in arb_id32(),
        obj_b in arb_id32(),
        body_base in prop::collection::vec(any::<u8>(), 1..32),
        body_left in prop::collection::vec(any::<u8>(), 1..32),
        body_right in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        prop_assume!(obj_a != obj_b);

        let key_a = SigningKey::from_bytes(&[seed_a; 32]);
        let key_b = SigningKey::from_bytes(&[seed_b; 32]);
        let signers = vec![
            make_auth(seed_a, "alice", "sync"),
            make_auth(seed_b, "bob", "sync"),
        ];
        let mut store = ConflictStore::new(
            signers,
            FreshnessWindow {
                max_age: 1_000,
                max_future_skew: 100,
            },
            RetentionPolicy { retain_for: 500 },
        );

        let ev_base = [1u8; 32];
        let ev_left = [2u8; 32];
        let ev_right = [3u8; 32];
        let ev_other = [4u8; 32];

        let base_hdr = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: Vec::new(),
            body: body_base,
        };
        let env_base = sign_envelope(&key_a, "alice", "sync", &base_hdr.encode(), ev_base, 100);
        prop_assert!(matches!(
            store.ingest(IngressPath::Local, &env_base, 100),
            Ok(IngestOutcome::Admitted { .. })
        ), "expected Ok(IngestOutcome::Admitted)");

        let left_hdr = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![ev_base],
            body: body_left,
        };
        let env_left = sign_envelope(&key_a, "alice", "sync", &left_hdr.encode(), ev_left, 101);
        prop_assert!(matches!(
            store.ingest(IngressPath::Remote, &env_left, 101),
            Ok(IngestOutcome::Admitted { .. })
        ), "expected Ok(IngestOutcome::Admitted)");

        // Concurrent sibling version sharing ev_base triggers a ConflictReported outcome.
        let right_hdr = VersionHeader {
            object_id: obj_a,
            resolves: None,
            parents: vec![ev_base],
            body: body_right,
        };
        let env_right = sign_envelope(&key_b, "bob", "sync", &right_hdr.encode(), ev_right, 102);
        let outcome = store
            .ingest(IngressPath::Remote, &env_right, 102)
            .expect("concurrent fork produces conflict report");
        prop_assert!(matches!(outcome, IngestOutcome::ConflictReported { .. }), "expected IngestOutcome::ConflictReported");
        prop_assert!(store.is_diverged(&obj_a));
        prop_assert!(store.open_report(&obj_a).is_some());
        prop_assert_eq!(store.open_report_count(), 1);

        // An unrelated object continues to ingest cleanly without divergence.
        let other_hdr = VersionHeader {
            object_id: obj_b,
            resolves: None,
            parents: Vec::new(),
            body: vec![7, 8, 9],
        };
        let env_other = sign_envelope(&key_a, "alice", "sync", &other_hdr.encode(), ev_other, 103);
        prop_assert!(matches!(
            store.ingest(IngressPath::Remote, &env_other, 103),
            Ok(IngestOutcome::Admitted { .. })
        ), "expected Ok(IngestOutcome::Admitted)");
        prop_assert!(!store.is_diverged(&obj_b));
    }
}
