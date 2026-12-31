//! Property-based integration tests for the B04 signature suites, B23 routing
//! state / topology change detection, and `federation::record_join` admission
//! pipeline.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use id_sync::federation::slices::b04_signature_suites::{
    SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, known_suite, signing_preimage,
};
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, Refusal, RouteObservation, RoutingMode, RoutingPolicy, RoutingState, changes,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn build_signed_cbor_envelope(
    signing_key: &SigningKey,
    suite_id: u64,
    event_id: &[u8],
    object_id: &[u8],
    payload_digest: &[u8],
    payload_len: u64,
    issued_at: u64,
    scope: &str,
    sig_override: Option<Vec<u8>>,
) -> Vec<u8> {
    let body_entries = vec![
        (
            Value::Text("event_id".to_owned()),
            Value::Bytes(event_id.to_vec()),
        ),
        (Value::Text("issued_at".to_owned()), Value::UInt(issued_at)),
        (
            Value::Text("key_id".to_owned()),
            Value::Text("key-1".to_owned()),
        ),
        (
            Value::Text("object_id".to_owned()),
            Value::Bytes(object_id.to_vec()),
        ),
        (
            Value::Text("payload_digest".to_owned()),
            Value::Bytes(payload_digest.to_vec()),
        ),
        (
            Value::Text("payload_len".to_owned()),
            Value::UInt(payload_len),
        ),
        (
            Value::Text("scope".to_owned()),
            Value::Text(scope.to_owned()),
        ),
        (Value::Text("suite".to_owned()), Value::UInt(suite_id)),
    ];
    let body_val = Value::Map(body_entries.clone());
    let body_bytes = encode_canonical(&body_val).unwrap();
    let preimage = signing_preimage(&body_bytes);
    let sig_bytes = sig_override.unwrap_or_else(|| signing_key.sign(&preimage).to_bytes().to_vec());

    let mut full_entries = body_entries;
    full_entries.push((Value::Text("signature".to_owned()), Value::Bytes(sig_bytes)));
    encode_canonical(&Value::Map(full_entries)).unwrap()
}

fn auth_for(identity: &str, key: &SigningKey, scopes: &[&str]) -> SignerAuthorization {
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
    fn b04_signature_suite_verifies_valid_and_fails_closed_on_policy_or_tamper(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        payload_len in 0u64..100_000,
        issued_at in 1u64..1_000_000,
        unknown_suite in 2u64..500,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let vk = key.verifying_key().to_bytes();
        let v1 = SuiteRegistry::v1();
        prop_assert!(v1.allows(SUITE_ED25519_DET_CBOR_V1));
        prop_assert!(known_suite(SUITE_ED25519_DET_CBOR_V1).is_some());

        let valid = build_signed_cbor_envelope(
            &key,
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            &event_id,
            &object_id,
            &payload_digest,
            payload_len,
            issued_at,
            "world/sync",
            None,
        );
        let verified = v1.verify(&valid, &vk).unwrap();
        prop_assert_eq!(verified.suite, SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(verified.event_id, event_id.to_vec());
        prop_assert_eq!(verified.object_id, object_id.to_vec());
        prop_assert_eq!(verified.payload_len, payload_len);
        prop_assert_eq!(verified.issued_at, issued_at);
        prop_assert_eq!(verified.scope, "world/sync");

        // Empty allowlist retires suite 1 fail-closed without touching envelope bytes.
        let retired = SuiteRegistry::with_allowlist(&[]);
        prop_assert!(retired.is_empty());
        let retired_err = retired.verify(&valid, &vk).unwrap_err();
        prop_assert_eq!(&retired_err, &SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1));
        prop_assert!(retired_err.is_policy_rejection());

        // Unknown suite fails closed before signature work.
        let unknown_env = build_signed_cbor_envelope(
            &key,
            unknown_suite,
            &event_id,
            &object_id,
            &payload_digest,
            payload_len,
            issued_at,
            "world/sync",
            Some(vec![0u8; 64]),
        );
        let unknown_err = v1.verify(&unknown_env, &vk).unwrap_err();
        prop_assert_eq!(&unknown_err, &SuiteError::UnknownSuite(unknown_suite));
        prop_assert!(unknown_err.is_policy_rejection());

        // Bad signature length fails cleanly with BadSignatureLength.
        let short_sig = build_signed_cbor_envelope(
            &key,
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            &event_id,
            &object_id,
            &payload_digest,
            payload_len,
            issued_at,
            "world/sync",
            Some(vec![0xAA; 12]),
        );
        prop_assert_eq!(v1.verify(&short_sig, &vk), Err(SuiteError::BadSignatureLength(12)));

        // Wrong 64-byte signature fails with InvalidSignature.
        let bad_sig = build_signed_cbor_envelope(
            &key,
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            &event_id,
            &object_id,
            &payload_digest,
            payload_len,
            issued_at,
            "world/sync",
            Some(vec![0x55; 64]),
        );
        prop_assert_eq!(v1.verify(&bad_sig, &vk), Err(SuiteError::InvalidSignature));
    }

    #[test]
    fn b23_routing_state_roundtrip_topology_changes_and_static_rollback(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        ev1 in any::<[u8; 32]>(),
        ev2 in any::<[u8; 32]>(),
        ev3 in any::<[u8; 32]>(),
        ev4 in any::<[u8; 32]>(),
        now in 200u64..800,
    ) {
        prop_assume!(seed_a != seed_b);
        let ids: BTreeSet<[u8; 32]> = [ev1, ev2, ev3, ev4].into_iter().collect();
        prop_assume!(ids.len() == 4);

        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let gate = IngestGate::new(
            vec![
                auth_for("peer-a", &key_a, &["route/main"]),
                auth_for("peer-b", &key_b, &["route/main"]),
            ],
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 10,
            },
        );
        let mut configured = BTreeSet::new();
        configured.insert("peer-a".to_owned());
        configured.insert("peer-b".to_owned());
        configured.insert("peer-c".to_owned());
        let mut static_links = BTreeSet::new();
        static_links.insert(("peer-a".to_owned(), "peer-c".to_owned()));

        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: 100,
            revalidate_after: 40,
            configured_peers: configured,
            static_links: static_links.clone(),
        };
        let mut state = RoutingState::new("route/main".to_owned(), gate, policy);

        // Observation 1: peer-a sees peer-b reachable.
        let mut links1 = BTreeMap::new();
        links1.insert("peer-b".to_owned(), LinkStatus::Reachable);
        let obs1 = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: "route/main".to_owned(),
            observed_at: now,
            expires_at: now + 80,
            links: links1,
        };
        let encoded1 = obs1.encode();
        prop_assert_eq!(RouteObservation::decode(&encoded1), Some(obs1.clone()));
        prop_assert_eq!(obs1.ttl(), 80);
        prop_assert_eq!(obs1.reachable_count(), 1);
        prop_assert_eq!(obs1.unreachable_count(), 0);

        let env1 = sign_envelope(&key_a, "peer-a", "route/main", &encoded1, ev1, now);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env1, now), Ok(()));
        let topo1 = state.topology(now);
        prop_assert!(topo1.links.contains(&("peer-a".to_owned(), "peer-b".to_owned())));
        prop_assert!(topo1.reachable().contains("peer-b"));

        // Observation claiming TTL > max_ttl is refused.
        let obs_long = RouteObservation {
            observed_at: now + 1,
            expires_at: now + 200,
            ..obs1.clone()
        };
        let env_long = sign_envelope(&key_a, "peer-a", "route/main", &obs_long.encode(), ev2, now + 1);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env_long, now + 1), Err(Refusal::TtlTooLong));

        // Observation 2: peer-a reports peer-b unreachable and peer-c reachable at now + 10.
        let mut links2 = BTreeMap::new();
        links2.insert("peer-b".to_owned(), LinkStatus::Unreachable);
        links2.insert("peer-c".to_owned(), LinkStatus::Reachable);
        let obs2 = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: "route/main".to_owned(),
            observed_at: now + 10,
            expires_at: now + 90,
            links: links2,
        };
        let env2 = sign_envelope(&key_a, "peer-a", "route/main", &obs2.encode(), ev3, now + 10);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env2, now + 10), Ok(()));

        // Older observation from peer-a is refused as Superseded.
        let env_old = sign_envelope(&key_a, "peer-a", "route/main", &encoded1, ev4, now);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env_old, now + 10), Err(Refusal::Superseded));

        let topo2 = state.topology(now + 10);
        let diff = changes(&topo1, &topo2);
        prop_assert!(!diff.is_empty());
        prop_assert!(diff.appeared.contains("peer-c"));
        prop_assert!(diff.vanished.contains("peer-b"));
        prop_assert!(diff.links_added.contains(&("peer-a".to_owned(), "peer-c".to_owned())));
        prop_assert!(diff.links_lost.contains(&("peer-a".to_owned(), "peer-b".to_owned())));

        // Past revalidate_after, peer-a is due for validation.
        prop_assert!(state.validation_due(now + 55).contains("peer-a"));

        // Static mode rollback ignores dynamic state and serves static_links.
        state.set_mode(RoutingMode::Static);
        prop_assert_eq!(state.mode(), RoutingMode::Static);
        let topo_static = state.topology(now + 10);
        prop_assert_eq!(topo_static.links, static_links);

        // Pruning past expiry drops expired observations even in Static mode.
        prop_assert_eq!(state.prune(now + 95), 1);
        prop_assert_eq!(state.held_observation_count(), 0);
    }

    #[test]
    fn record_join_rejects_mismatched_event_id_and_non_envelope_bodies(
        body in prop::collection::vec(any::<u8>(), 1..64),
        wrong_id in any::<[u8; 32]>(),
        vk in any::<[u8; 32]>(),
        obj_id in any::<[u8; 32]>(),
    ) {
        let digest = *blake3::hash(&body).as_bytes();
        prop_assume!(wrong_id != digest);

        prop_assert!(is_joined_record(&digest, &body));
        prop_assert_eq!(
            check_join(&wrong_id, &vk, &obj_id, &body),
            Err(JoinRefusal::EventIdMismatch)
        );

        // Prefixing invalid CBOR major/additional byte 0xFF guarantees BodyNotEnvelope.
        let mut non_cbor = vec![0xFFu8; 4];
        non_cbor.extend_from_slice(&body);
        let non_cbor_digest = *blake3::hash(&non_cbor).as_bytes();
        prop_assert!(is_joined_record(&non_cbor_digest, &non_cbor));
        prop_assert_eq!(
            check_join(&non_cbor_digest, &vk, &obj_id, &non_cbor),
            Err(JoinRefusal::BodyNotEnvelope)
        );
    }
}
