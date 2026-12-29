//! Property-based tests for federation slices B04 (`b04_signature_suites`),
//! B08 (`b08_sync_scope`), and B15 (`b15_peer_priority`).
//!
//! Covers canonical-CBOR Ed25519 suite verification and allowlist rejection,
//! sync-scope exclusion/retention/capacity and peer-policy gating, and
//! deterministic remote priority planning with bounded search execution.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, known_suite,
    signing_preimage,
};
use id_sync::federation::slices::b08_sync_scope::{
    ObjectKind, ScopedRecord, SyncScopeConfig, exclusion, plan_exchange, within_capacity,
};
use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, RoutingAdvice, Search, StopReason, plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{
    GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn signing_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn build_b04_envelope(sk: &SigningKey, suite_id: u64, body_bytes: Vec<u8>) -> Vec<u8> {
    // Current production envelope shape (b04 verify): the signed body is a
    // canonical CBOR map with typed fields event_id, issued_at, key_id,
    // object_id, payload_digest, payload_len, scope, suite; the signature
    // field is appended after signing the body preimage.
    let payload_len = u64::try_from(body_bytes.len()).unwrap_or(0);
    let body_entries = vec![
        (
            Value::Text("event_id".to_owned()),
            Value::Bytes(vec![0xE1; 32]),
        ),
        (Value::Text("issued_at".to_owned()), Value::UInt(1)),
        (
            Value::Text("key_id".to_owned()),
            Value::Text("key-v1".to_owned()),
        ),
        (
            Value::Text("object_id".to_owned()),
            Value::Bytes(vec![0xE2; 32]),
        ),
        (
            Value::Text("payload_digest".to_owned()),
            Value::Bytes(vec![0xE3; 32]),
        ),
        (
            Value::Text("payload_len".to_owned()),
            Value::UInt(payload_len),
        ),
        (
            Value::Text("scope".to_owned()),
            Value::Text("scope-1".to_owned()),
        ),
        (Value::Text("suite".to_owned()), Value::UInt(suite_id)),
    ];
    let body_cbor = encode_canonical(&Value::Map(body_entries.clone())).unwrap();
    let preimage = signing_preimage(&body_cbor);
    let sig = sk.sign(&preimage).to_bytes().to_vec();
    let mut full_entries = body_entries;
    full_entries.push((Value::Text("signature".to_owned()), Value::Bytes(sig)));
    encode_canonical(&Value::Map(full_entries)).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn b04_suite_registry_verify_and_fail_closed(
        seed in any::<[u8; 32]>(),
        body in prop::collection::vec(any::<u8>(), 0..64),
        unknown_suite in 2u64..10_000u64,
    ) {
        let sk = signing_key(seed);
        let pk = sk.verifying_key().to_bytes();

        // Preimage starts with domain prefix followed by 0x00 and exact body bytes.
        let pre = signing_preimage(&body);
        prop_assert!(pre.starts_with(SIGNATURE_DOMAIN_PREFIX));
        prop_assert_eq!(pre[SIGNATURE_DOMAIN_PREFIX.len()], 0x00);
        prop_assert_eq!(&pre[SIGNATURE_DOMAIN_PREFIX.len() + 1..], body.as_slice());

        let reg = SuiteRegistry::v1();
        prop_assert!(known_suite(SUITE_ED25519_DET_CBOR_V1).is_some());
        prop_assert!(reg.allows(SUITE_ED25519_DET_CBOR_V1));

        // Valid v1 envelope verifies cleanly.
        let env = build_b04_envelope(&sk, u64::from(SUITE_ED25519_DET_CBOR_V1), body.clone());
        let verified = reg.verify(&env, &pk).unwrap();
        prop_assert_eq!(verified.suite, SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(verified.payload_len, u64::try_from(body.len()).unwrap());

        // Empty allowlist rejects v1 with DisallowedSuite.
        let empty_reg = SuiteRegistry::with_allowlist(&[]);
        prop_assert_eq!(
            empty_reg.verify(&env, &pk),
            Err(SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1))
        );

        // Unknown suite ID fails closed.
        let bad_suite_env = build_b04_envelope(&sk, unknown_suite, vec![1, 2, 3]);
        prop_assert_eq!(
            reg.verify(&bad_suite_env, &pk),
            Err(SuiteError::UnknownSuite(unknown_suite))
        );
    }

    #[test]
    fn b08_sync_scope_capacity_retention_and_plan_exchange(
        count in 1usize..12usize,
        cap in 1usize..6usize,
        retention in 10u64..500u64,
        now in 1_000u64..100_000u64,
    ) {
        let config = SyncScopeConfig::new("scope-sync", "domain-a")
            .with_capacity(cap)
            .with_retention(retention);

        let local: Vec<ScopedRecord> = (0..count)
            .map(|i| {
                ScopedRecord::live(
                    format!("rec-{i:02}"),
                    "scope-sync",
                    "domain-a",
                    format!("dig-{i:02}"),
                    now - (i as u64 % retention),
                )
            })
            .collect();

        // within_capacity never keeps more than cap records.
        let (kept, evicted) = within_capacity(&local, &config, now);
        prop_assert!(kept.len() <= cap);
        prop_assert_eq!(kept.len() + evicted.len(), local.len());

        // Tombstones and out-of-scope records are always excluded.
        let tomb = ScopedRecord::tombstone("rec-dead", "scope-sync", "domain-a", now);
        prop_assert!(exclusion(&tomb, ObjectKind::Content, &config, now).is_some());
        let wrong_scope = ScopedRecord::live("rec-other", "other-scope", "domain-a", "d", now);
        prop_assert!(exclusion(&wrong_scope, ObjectKind::Content, &config, now).is_some());

        // Identical local and remote sets under a FullyTrusted policy converge with no pending transfer.
        let policy = PeerPolicy {
            peer_id: "peer-a".to_owned(),
            class: PeerClass::FullyTrusted,
            operations: BTreeSet::from([Operation::AcceptData, Operation::SendData]),
            relay_granted: false,
            scope: "scope-sync".to_owned(),
            policy_version: 1,
            valid_from: None,
            expires_at: None,
        };
        let plan = plan_exchange(&config, &local, &local, Some(&policy), &GateEvidence::all_pass(), now);
        prop_assert!(!plan.has_pending_transfer());
        prop_assert!(plan.converged());
    }

    #[test]
    fn b15_peer_priority_ordering_and_search_bounds(
        req_bytes in any::<[u8; 32]>(),
        prio_a in 0u32..100u32,
        prio_b in 0u32..100u32,
        prio_c in 0u32..100u32,
        down_a in any::<bool>(),
        now in 1_000u64..100_000u64,
    ) {
        let remotes = vec![
            RemoteEntry { peer_id: "p-a".to_owned(), priority: prio_a },
            RemoteEntry { peer_id: "p-b".to_owned(), priority: prio_b },
            RemoteEntry { peer_id: "p-c".to_owned(), priority: prio_c },
        ];
        let mut policies = BTreeMap::new();
        for p in ["p-a", "p-b", "p-c"] {
            policies.insert(
                p.to_owned(),
                PeerPolicy {
                    peer_id: p.to_owned(),
                    class: PeerClass::FullyTrusted,
                    operations: BTreeSet::from([Operation::AcceptData, Operation::SendData]),
                    relay_granted: false,
                    scope: "s".to_owned(),
                    policy_version: 1,
                    valid_from: None,
                    expires_at: None,
                },
            );
        }
        let disabled = BTreeSet::new();
        let mut advice = RoutingAdvice { down: BTreeSet::new() };
        if down_a {
            advice.down.insert("p-a".to_owned());
        }

        let p1 = plan(RequestId(req_bytes), &remotes, &policies, &disabled, Some(&advice), now);
        let p2 = plan(RequestId(req_bytes), &remotes, &policies, &disabled, Some(&advice), now);
        // Deterministic ordering for equal inputs.
        prop_assert_eq!(&p1.order, &p2.order);
        prop_assert_eq!(p1.order.len(), 3);
        if down_a {
            // Reported-down peer is strictly demoted behind non-down peers.
            prop_assert_eq!(p1.order.last().map(String::as_str), Some("p-a"));
        }

        // One remote's NotFound never stops the search before remaining remotes are asked.
        let mut search = Search::new(p1, 2, true, now + 100);
        prop_assert!(search.record_local(Answer::NotFound).is_ok());
        let mut asked = 0usize;
        while let Ok(Next::Ask(peer)) = search.next(now + 1) {
            asked += 1;
            prop_assert!(search.record_remote(&peer, Answer::NotFound).is_ok());
        }
        prop_assert_eq!(asked, 3);
        prop_assert_eq!(search.next(now + 1), Ok(Next::Stop(StopReason::Exhausted)));
        prop_assert!(search.outcome().results.is_empty());
    }
}
