//! Property-based integration tests for `id_worlds::multi_node_session::trust`.
//!
//! Covers canonical signing-byte domain separation and length-prefixed field
//! boundary injectivity, weak/torsion Ed25519 key rejection on `pin_host`,
//! whitespace/zero-TTL/saturating-expiry validation, carrier non-downgrade and
//! cross-world write policy enforcement, multi-route epoch/nonce isolation,
//! atomic non-mutation on every verification failure, and `sig_serde` JSON
//! decoding edge cases.

use ed25519_dalek::SigningKey;
use id_worlds::multi_node_session::trust::{
    CROSS_WORLD_FRAME_DOMAIN, CrossHostTrustError, CrossHostTrustPolicy, CrossHostTrustStore,
    CrossWorldFrame, DEFAULT_MAX_ATTESTATION_TTL_MS, DEFAULT_MAX_CLOCK_SKEW_MS,
    HOST_ATTESTATION_DOMAIN, HostAttestation,
};
use id_worlds::multi_transport::{AsymmetricRoutePolicy, CarrierKind, TransportError};
use proptest::prelude::*;

fn https_route_policy() -> AsymmetricRoutePolicy {
    AsymmetricRoutePolicy {
        min_carrier: CarrierKind::Https,
        read_carrier: CarrierKind::Https,
        write_carrier: CarrierKind::Https,
    }
}

fn low_carrier_strategy() -> impl Strategy<Value = CarrierKind> {
    prop_oneof![
        Just(CarrierKind::Gopher),
        Just(CarrierKind::Telnet),
        Just(CarrierKind::SneakernetBundle),
    ]
}

fn high_carrier_strategy() -> impl Strategy<Value = CarrierKind> {
    prop_oneof![
        Just(CarrierKind::GeminiTls),
        Just(CarrierKind::Https),
        Just(CarrierKind::Ssh),
        Just(CarrierKind::IrohQuic),
    ]
}

proptest! {
    /// `HostAttestation` and `CrossWorldFrame` canonical signing bytes always
    /// start with their distinct NUL-terminated domain tags, and shifting bytes
    /// across adjacent length-prefixed string fields never causes a collision.
    #[test]
    fn canonical_signing_bytes_domain_separated_and_boundary_injective(
        seed in any::<[u8; 32]>(),
        prefix in "[a-z]{1,6}",
        bridge in "[a-z]{1,6}",
        suffix in "[a-z]{1,6}",
        epoch in any::<u64>(),
        policy_digest in any::<[u8; 32]>(),
        nonce in 1u64..=10_000,
        payload in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let Ok(att) = HostAttestation::sign(
            &key,
            "world-src",
            epoch,
            policy_digest,
            true,
            1_000,
            60_000,
        ) else {
            return Err(TestCaseError::fail("HostAttestation::sign failed"));
        };

        let att_bytes = att.canonical_signing_bytes();
        prop_assert!(att_bytes.starts_with(HOST_ATTESTATION_DOMAIN));
        prop_assert!(!att_bytes.starts_with(CROSS_WORLD_FRAME_DOMAIN));

        let target_a = format!("{prefix}{bridge}");
        let participant_a = suffix.clone();
        let target_b = prefix;
        let participant_b = format!("{bridge}{suffix}");

        let Ok(frame_a) = CrossWorldFrame::sign(
            &key,
            att.clone(),
            target_a,
            participant_a,
            nonce,
            payload.clone(),
        ) else {
            return Err(TestCaseError::fail("CrossWorldFrame::sign A failed"));
        };
        let Ok(frame_b) = CrossWorldFrame::sign(
            &key,
            att,
            target_b,
            participant_b,
            nonce,
            payload,
        ) else {
            return Err(TestCaseError::fail("CrossWorldFrame::sign B failed"));
        };

        let bytes_a = frame_a.canonical_signing_bytes();
        let bytes_b = frame_b.canonical_signing_bytes();
        prop_assert!(bytes_a.starts_with(CROSS_WORLD_FRAME_DOMAIN));
        prop_assert!(bytes_b.starts_with(CROSS_WORLD_FRAME_DOMAIN));
        prop_assert_ne!(bytes_a, bytes_b);
        prop_assert_eq!(frame_a.verify_frame_signature(), Ok(()));
        prop_assert_eq!(frame_b.verify_frame_signature(), Ok(()));
    }

    /// Whitespace-only identifiers and zero TTLs are rejected fail-closed at
    /// signing time; saturating expiry at `u64::MAX` still expires at `u64::MAX`.
    #[test]
    fn signing_rejects_blank_fields_and_zero_ttl_and_handles_u64_max_expiry(
        seed in any::<[u8; 32]>(),
        spaces in "[ \t\n]{0,8}",
        policy_digest in any::<[u8; 32]>(),
        ttl_ms in 1u64..=DEFAULT_MAX_ATTESTATION_TTL_MS,
    ) {
        let key = SigningKey::from_bytes(&seed);

        prop_assert_eq!(
            HostAttestation::sign(&key, &spaces, 1, policy_digest, true, 100, ttl_ms),
            Err(CrossHostTrustError::EmptyField { field: "world_id" })
        );
        prop_assert_eq!(
            HostAttestation::sign(&key, "world-a", 1, policy_digest, true, 100, 0),
            Err(CrossHostTrustError::InvalidTtl {
                ttl_ms: 0,
                max_ttl_ms: DEFAULT_MAX_ATTESTATION_TTL_MS,
            })
        );

        let Ok(att_max) = HostAttestation::sign(
            &key,
            "world-a",
            1,
            policy_digest,
            true,
            u64::MAX,
            ttl_ms,
        ) else {
            return Err(TestCaseError::fail("u64::MAX attestation sign failed"));
        };
        prop_assert_eq!(att_max.expires_at_ms(), u64::MAX);

        let mut policy = CrossHostTrustPolicy::default();
        prop_assert!(policy.pin_host(att_max.host_key, "host-max").is_ok());
        let mut store = CrossHostTrustStore::new(policy);
        prop_assert_eq!(
            store.verify_attestation(&att_max, u64::MAX),
            Err(CrossHostTrustError::Expired {
                now_ms: u64::MAX,
                expires_at_ms: u64::MAX,
            })
        );
        prop_assert_eq!(store.highest_epoch(&att_max.host_key, "world-a"), None);

        prop_assert_eq!(
            CrossWorldFrame::sign(&key, att_max.clone(), &spaces, "alice", 1, vec![]),
            Err(CrossHostTrustError::EmptyField {
                field: "target_world_id",
            })
        );
        prop_assert_eq!(
            CrossWorldFrame::sign(&key, att_max, "world-b", &spaces, 1, vec![]),
            Err(CrossHostTrustError::EmptyField {
                field: "source_participant_id",
            })
        );
    }

    /// `CrossHostTrustPolicy::pin_host` rejects known weak/low-order Ed25519
    /// public keys without mutating `pinned_hosts`, and accepts valid keys.
    #[test]
    fn policy_pin_host_rejects_weak_keys_and_pins_valid_keys(
        seed in any::<[u8; 32]>(),
        label in "[a-z0-9_-]{1,16}",
    ) {
        let mut policy = CrossHostTrustPolicy::default();
        let all_zero = [0u8; 32];
        let mut identity_point = [0u8; 32];
        identity_point[0] = 1;

        prop_assert!(matches!(
            policy.pin_host(all_zero, "weak-zero"),
            Err(CrossHostTrustError::InvalidPublicKey(_))
        ));
        prop_assert!(!policy.is_pinned(&all_zero));

        prop_assert!(matches!(
            policy.pin_host(identity_point, "weak-id"),
            Err(CrossHostTrustError::InvalidPublicKey(_))
        ));
        prop_assert!(!policy.is_pinned(&identity_point));

        let key = SigningKey::from_bytes(&seed);
        let host_key = key.verifying_key().to_bytes();
        prop_assert_eq!(policy.pin_host(host_key, label), Ok(()));
        prop_assert!(policy.is_pinned(&host_key));
    }

    /// Carrier downgrade, same-world frames, and forbidden cross-world writes
    /// are rejected atomically without advancing `highest_epoch` or `last_nonce`.
    #[test]
    fn cross_world_frame_enforces_carrier_policy_and_atomic_non_mutation(
        seed in any::<[u8; 32]>(),
        epoch in 1u64..=1_000,
        nonce in 1u64..=1_000,
        low_carrier in low_carrier_strategy(),
        high_carrier in high_carrier_strategy(),
        policy_digest in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let now_ms = 10_000u64;
        let Ok(att_allowed) = HostAttestation::sign(
            &key,
            "world-src",
            epoch,
            policy_digest,
            true,
            now_ms,
            60_000,
        ) else {
            return Err(TestCaseError::fail("sign allowed att failed"));
        };
        let Ok(att_denied) = HostAttestation::sign(
            &key,
            "world-src",
            epoch,
            policy_digest,
            false,
            now_ms,
            60_000,
        ) else {
            return Err(TestCaseError::fail("sign denied att failed"));
        };

        let mut policy = CrossHostTrustPolicy::default();
        prop_assert_eq!(policy.pin_host(att_allowed.host_key, "src"), Ok(()));
        let mut store = CrossHostTrustStore::new(policy);
        let route_policy = https_route_policy();

        let Ok(valid_frame) = CrossWorldFrame::sign(
            &key,
            att_allowed.clone(),
            "world-dst",
            "participant-1",
            nonce,
            payload.clone(),
        ) else {
            return Err(TestCaseError::fail("sign valid_frame failed"));
        };

        // 1. Carrier downgrade leaves store completely unchanged.
        let before = store.clone();
        let downgrade_res = store.verify_cross_world_frame(
            &valid_frame,
            true,
            low_carrier,
            &route_policy,
            now_ms,
        );
        prop_assert!(matches!(
            downgrade_res,
            Err(CrossHostTrustError::RoutePolicyViolation(
                TransportError::CarrierDowngrade { .. }
            ))
        ), "expected variant match");
        prop_assert_eq!(&store, &before);

        // 2. Target world forbidding cross-world writes leaves store unchanged.
        let target_denied = store.verify_cross_world_frame(
            &valid_frame,
            false,
            high_carrier,
            &route_policy,
            now_ms,
        );
        prop_assert_eq!(
            target_denied,
            Err(CrossHostTrustError::CrossWorldWriteForbidden {
                world_id: "world-dst".to_owned(),
            })
        );
        prop_assert_eq!(&store, &before);

        // 3. Source attestation forbidding cross-world writes leaves store unchanged.
        let Ok(src_denied_frame) = CrossWorldFrame::sign(
            &key,
            att_denied,
            "world-dst",
            "participant-1",
            nonce,
            payload.clone(),
        ) else {
            return Err(TestCaseError::fail("sign src_denied_frame failed"));
        };
        prop_assert_eq!(
            store.verify_cross_world_frame(
                &src_denied_frame,
                true,
                high_carrier,
                &route_policy,
                now_ms,
            ),
            Err(CrossHostTrustError::CrossWorldWriteForbidden {
                world_id: "world-src".to_owned(),
            })
        );
        prop_assert_eq!(&store, &before);

        // 4. Same-world frame is rejected without mutating store.
        let Ok(same_world_frame) = CrossWorldFrame::sign(
            &key,
            att_allowed,
            "world-src",
            "participant-1",
            nonce,
            payload,
        ) else {
            return Err(TestCaseError::fail("sign same_world_frame failed"));
        };
        prop_assert_eq!(
            store.verify_cross_world_frame(
                &same_world_frame,
                true,
                high_carrier,
                &route_policy,
                now_ms,
            ),
            Err(CrossHostTrustError::SameWorldCrossFrame {
                world_id: "world-src".to_owned(),
            })
        );
        prop_assert_eq!(&store, &before);

        // 5. Valid frame succeeds and commits both epoch and nonce atomically.
        prop_assert_eq!(
            store.verify_cross_world_frame(
                &valid_frame,
                true,
                high_carrier,
                &route_policy,
                now_ms,
            ),
            Ok(())
        );
        prop_assert_eq!(
            store.highest_epoch(&valid_frame.source_attestation.host_key, "world-src"),
            Some(epoch)
        );
        prop_assert_eq!(
            store.last_nonce(
                &valid_frame.source_attestation.host_key,
                "world-src",
                "world-dst",
            ),
            Some(nonce)
        );
    }

    /// Epoch and nonce watermarks are isolated per `(host_key, source_world, target_world)`
    /// route; advancing route A never interferes with route B, and forward clock skew
    /// beyond `DEFAULT_MAX_CLOCK_SKEW_MS` is rejected without mutating watermarks.
    #[test]
    fn multi_route_watermark_isolation_and_clock_skew_boundary(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        epoch_a in 10u64..=500,
        epoch_b in 1u64..=9,
        nonce_a in 10u64..=500,
        nonce_b in 1u64..=9,
        skew_excess in 1u64..=60_000,
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let host_a = key_a.verifying_key().to_bytes();
        let host_b = key_b.verifying_key().to_bytes();
        prop_assume!(host_a != host_b);

        let now_ms = 100_000u64;
        let mut policy = CrossHostTrustPolicy::default();
        prop_assert_eq!(policy.pin_host(host_a, "host-a"), Ok(()));
        prop_assert_eq!(policy.pin_host(host_b, "host-b"), Ok(()));
        let mut store = CrossHostTrustStore::new(policy);
        let route_policy = https_route_policy();

        let Ok(att_a) = HostAttestation::sign(&key_a, "world-1", epoch_a, [1u8; 32], true, now_ms, 60_000) else {
            return Err(TestCaseError::fail("sign att_a failed"));
        };
        let Ok(frame_a) = CrossWorldFrame::sign(&key_a, att_a, "world-2", "alice", nonce_a, vec![1, 2]) else {
            return Err(TestCaseError::fail("sign frame_a failed"));
        };
        prop_assert_eq!(
            store.verify_cross_world_frame(&frame_a, true, CarrierKind::Https, &route_policy, now_ms),
            Ok(())
        );

        // Route B has lower epoch and lower nonce, but distinct host_key -> must succeed.
        let Ok(att_b) = HostAttestation::sign(&key_b, "world-1", epoch_b, [2u8; 32], true, now_ms, 60_000) else {
            return Err(TestCaseError::fail("sign att_b failed"));
        };
        let Ok(frame_b) = CrossWorldFrame::sign(&key_b, att_b, "world-2", "bob", nonce_b, vec![3, 4]) else {
            return Err(TestCaseError::fail("sign frame_b failed"));
        };
        prop_assert_eq!(
            store.verify_cross_world_frame(&frame_b, true, CarrierKind::Ssh, &route_policy, now_ms),
            Ok(())
        );
        prop_assert_eq!(store.highest_epoch(&host_a, "world-1"), Some(epoch_a));
        prop_assert_eq!(store.highest_epoch(&host_b, "world-1"), Some(epoch_b));
        prop_assert_eq!(store.last_nonce(&host_a, "world-1", "world-2"), Some(nonce_a));
        prop_assert_eq!(store.last_nonce(&host_b, "world-1", "world-2"), Some(nonce_b));

        // Future issuance beyond max_clock_skew_ms must be rejected without mutating watermarks.
        let future_issued = now_ms
            .saturating_add(DEFAULT_MAX_CLOCK_SKEW_MS)
            .saturating_add(skew_excess);
        let Ok(att_future) = HostAttestation::sign(
            &key_a,
            "world-1",
            epoch_a.saturating_add(1),
            [1u8; 32],
            true,
            future_issued,
            60_000,
        ) else {
            return Err(TestCaseError::fail("sign att_future failed"));
        };
        let snapshot = store.clone();
        prop_assert_eq!(
            store.verify_attestation(&att_future, now_ms),
            Err(CrossHostTrustError::IssuedInFuture {
                issued_at_ms: future_issued,
                now_ms,
                max_skew_ms: DEFAULT_MAX_CLOCK_SKEW_MS,
            })
        );
        prop_assert_eq!(&store, &snapshot);
    }

    /// `sig_serde` rejects malformed or wrong-length hex signatures in JSON.
    #[test]
    fn host_attestation_json_rejects_bad_signature_hex(
        seed in any::<[u8; 32]>(),
        bad_sig in prop_oneof![
            "[0-9a-f]{0,127}",
            "[0-9a-f]{129,140}",
            "[g-z]{128}",
        ],
    ) {
        let key = SigningKey::from_bytes(&seed);
        let Ok(att) = HostAttestation::sign(&key, "world-x", 1, [0u8; 32], true, 1_000, 60_000) else {
            return Err(TestCaseError::fail("sign att failed"));
        };
        let Ok(mut val) = serde_json::to_value(&att) else {
            return Err(TestCaseError::fail("to_value failed"));
        };
        if let Some(obj) = val.as_object_mut() {
            obj.insert("signature".to_owned(), serde_json::Value::String(bad_sig));
        }
        let decoded: Result<HostAttestation, _> = serde_json::from_value(val);
        prop_assert!(decoded.is_err());
    }
}
