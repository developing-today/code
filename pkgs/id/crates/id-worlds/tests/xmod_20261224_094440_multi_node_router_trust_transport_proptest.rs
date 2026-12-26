//! Cross-module property-based tests for `multi_node_session::router`,
//! `multi_node_session::trust`, and `multi_transport` (`id-worlds` audit batch
//! `20261224-094440`).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::multi_node_session::trust::DEFAULT_MAX_ATTESTATION_TTL_MS;
use id_worlds::multi_node_session::{
    CrossHostTrustError, CrossHostTrustPolicy, CrossHostTrustStore, CrossWorldFrame,
    HostAttestation, MultiNodeSessionError, MultiNodeSessionRouter,
};
use id_worlds::multi_transport::{
    AsymmetricRoutePolicy, CarrierKind, JoinAccess, StoreAndForwardEnvelope, TransportError,
    WorldJoinPolicy, verify_store_and_forward_receipt,
};
use proptest::prelude::*;

fn arb_carrier() -> impl Strategy<Value = CarrierKind> {
    prop_oneof![
        Just(CarrierKind::Gopher),
        Just(CarrierKind::Telnet),
        Just(CarrierKind::SneakernetBundle),
        Just(CarrierKind::GeminiTls),
        Just(CarrierKind::Https),
        Just(CarrierKind::Ssh),
        Just(CarrierKind::IrohQuic),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `CarrierKind` security tiers are bounded in `0..=3`, `WorldJoinPolicy`
    /// enforces non-downgrade / read-only fallback, and `verify_store_and_forward_receipt`
    /// prioritizes capability revocation before carrier checks.
    #[test]
    fn prop_multi_transport_policy_and_receipt_invariants(
        min_carrier in arb_carrier(),
        read_carrier in arb_carrier(),
        write_carrier in arb_carrier(),
        incoming_carrier in arb_carrier(),
        allow_ro in any::<bool>(),
        is_write in any::<bool>(),
        revoked in any::<bool>(),
    ) {
        prop_assert!(min_carrier.security_tier() <= 3);
        prop_assert_eq!(min_carrier.supports_writes(), !matches!(min_carrier, CarrierKind::Gopher));

        let join_policy = WorldJoinPolicy {
            min_join_carrier: min_carrier,
            allow_read_only_below_min: allow_ro,
        };
        let join_res = join_policy.authorize_join(incoming_carrier);
        if incoming_carrier.security_tier() >= min_carrier.security_tier() {
            prop_assert_eq!(join_res, Ok(JoinAccess::Full));
        } else if allow_ro {
            prop_assert_eq!(join_res, Ok(JoinAccess::ReadOnly));
        } else {
            prop_assert!(matches!(join_res, Err(TransportError::CarrierDowngrade { .. })), "expected Err");
        }

        let route_policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier,
            write_carrier,
        };
        let route_valid = read_carrier.security_tier() >= min_carrier.security_tier()
            && write_carrier.security_tier() >= min_carrier.security_tier()
            && write_carrier.supports_writes();
        prop_assert_eq!(route_policy.validate().is_ok(), route_valid);

        let env = StoreAndForwardEnvelope {
            envelope_id: "env-1".to_owned(),
            capability_id: "cap-1".to_owned(),
            carrier: incoming_carrier,
            is_write,
            payload: "hello".to_owned(),
        };
        let mut revoked_set = BTreeSet::new();
        if revoked {
            revoked_set.insert("cap-1".to_owned());
        }
        let receipt_res = verify_store_and_forward_receipt(&env, &route_policy, &revoked_set);
        if revoked {
            prop_assert_eq!(
                receipt_res,
                Err(TransportError::CapabilityRevoked("cap-1".to_owned()))
            );
        } else if is_write && !incoming_carrier.supports_writes() {
            prop_assert_eq!(receipt_res, Err(TransportError::ReadOnlyCarrier(incoming_carrier)));
        } else if incoming_carrier.security_tier() < min_carrier.security_tier() {
            prop_assert!(matches!(receipt_res, Err(TransportError::CarrierDowngrade { .. })), "expected Err");
        } else {
            prop_assert_eq!(receipt_res, Ok(()));
        }
    }

    /// `HostAttestation::sign` and `CrossHostTrustStore::verify_attestation` enforce
    /// valid Ed25519 signatures, host pinning, saturating expiry, and non-zero TTL.
    #[test]
    fn prop_host_attestation_and_trust_store_pinning(
        secret_bytes in prop::array::uniform32(any::<u8>()),
        policy_digest in prop::array::uniform32(any::<u8>()),
        world_suffix in "[a-z0-9]{1,12}",
        epoch in 1u64..=100u64,
        issued_at_ms in 100_000u64..=10_000_000u64,
        ttl_ms in 1u64..=DEFAULT_MAX_ATTESTATION_TTL_MS,
    ) {
        let signing_key = SigningKey::from_bytes(&secret_bytes);
        let host_key = signing_key.verifying_key().to_bytes();
        let world_id = format!("world-{world_suffix}");

        // Reject empty world_id and zero TTL.
        prop_assert!(matches!(
            HostAttestation::sign(&signing_key, "   ", epoch, policy_digest, true, issued_at_ms, ttl_ms),
            Err(CrossHostTrustError::EmptyField { field: "world_id" })
        ), "expected Err");
        prop_assert!(matches!(
            HostAttestation::sign(&signing_key, &world_id, epoch, policy_digest, true, issued_at_ms, 0),
            Err(CrossHostTrustError::InvalidTtl { ttl_ms: 0, .. })
        ), "expected Err");

        let att = HostAttestation::sign(
            &signing_key,
            &world_id,
            epoch,
            policy_digest,
            true,
            issued_at_ms,
            ttl_ms,
        )
        .map_err(|err| TestCaseError::fail(format!("attestation sign failed: {err}")))?;
        prop_assert_eq!(att.expires_at_ms(), issued_at_ms.saturating_add(ttl_ms));
        prop_assert!(att.verify_signature().is_ok());

        // Unpinned host must be rejected.
        let mut unpinned_store = CrossHostTrustStore::new(CrossHostTrustPolicy::default());
        prop_assert!(unpinned_store.verify_attestation(&att, issued_at_ms).is_err());

        // Pinned host succeeds within TTL and records highest epoch.
        let mut policy = CrossHostTrustPolicy::default();
        policy
            .pin_host(host_key, "host-a")
            .map_err(|err| TestCaseError::fail(format!("pin_host failed: {err}")))?;
        prop_assert!(policy.is_pinned(&host_key));
        let mut pinned_store = CrossHostTrustStore::new(policy);
        pinned_store
            .verify_attestation(&att, issued_at_ms)
            .map_err(|err| TestCaseError::fail(format!("verify_attestation failed: {err}")))?;
        prop_assert_eq!(pinned_store.highest_epoch(&host_key, &world_id), Some(epoch));
    }

    /// `MultiNodeSessionRouter` isolates join capabilities and resume tokens across
    /// worlds, tracks disconnect/resume counts, and enforces signed cross-world frame
    /// delivery with strict nonce monotonicity.
    #[test]
    fn prop_multi_node_router_isolation_resume_and_replay_protection(
        secret_a in prop::array::uniform32(any::<u8>()),
        secret_b in prop::array::uniform32(any::<u8>()),
        cap_a in prop::array::uniform32(any::<u8>()),
        policy_digest in prop::array::uniform32(any::<u8>()),
        nonce_1 in 1u64..=10_000u64,
        payload in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let key_a = SigningKey::from_bytes(&secret_a);
        let key_b = SigningKey::from_bytes(&secret_b);
        let pub_a = key_a.verifying_key().to_bytes();
        let pub_b = key_b.verifying_key().to_bytes();

        let mut trust_policy = CrossHostTrustPolicy::default();
        trust_policy
            .pin_host(pub_a, "host-a")
            .map_err(|err| TestCaseError::fail(format!("pin host a failed: {err}")))?;
        trust_policy
            .pin_host(pub_b, "host-b")
            .map_err(|err| TestCaseError::fail(format!("pin host b failed: {err}")))?;

        let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(trust_policy));
        let route_policy = AsymmetricRoutePolicy {
            min_carrier: CarrierKind::Https,
            read_carrier: CarrierKind::Https,
            write_carrier: CarrierKind::IrohQuic,
        };

        router
            .register_world_authority("world-a", pub_a, true, route_policy.clone())
            .map_err(|err| TestCaseError::fail(format!("register world-a failed: {err}")))?;
        router
            .register_world_authority("world-b", pub_b, true, route_policy)
            .map_err(|err| TestCaseError::fail(format!("register world-b failed: {err}")))?;

        router
            .mint_world_join_cap("world-a", cap_a)
            .map_err(|err| TestCaseError::fail(format!("mint cap failed: {err}")))?;

        // Re-minting or presenting world-a's cap for world-b must fail closed.
        prop_assert!(matches!(
            router.mint_world_join_cap("world-b", cap_a),
            Err(MultiNodeSessionError::CrossWorldCapabilityReuse { .. })
        ), "expected Err");
        prop_assert!(matches!(
            router.attach_participant("alice", "world-b", cap_a, CarrierKind::Https, "tok-b"),
            Err(MultiNodeSessionError::CrossWorldCapabilityReuse { .. })
        ), "expected Err");

        // Attach, disconnect, refuse wrong token, and resume cleanly on world-a.
        let link = router
            .attach_participant("alice", "world-a", cap_a, CarrierKind::Https, "tok-a")
            .map_err(|err| TestCaseError::fail(format!("attach failed: {err}")))?;
        prop_assert!(link.connected);
        prop_assert_eq!(link.resume_count, 0);

        router
            .disconnect_world_link("alice", "world-a")
            .map_err(|err| TestCaseError::fail(format!("disconnect failed: {err}")))?;
        prop_assert!(matches!(
            router.resume_world_link("alice", "world-a", "wrong-tok", CarrierKind::Https),
            Err(MultiNodeSessionError::InvalidResumeToken { .. })
        ), "expected Err");
        let resumed = router
            .resume_world_link("alice", "world-a", "tok-a", CarrierKind::IrohQuic)
            .map_err(|err| TestCaseError::fail(format!("resume failed: {err}")))?;
        prop_assert!(resumed.connected);
        prop_assert_eq!(resumed.resume_count, 1);

        // Signed cross-world frame delivers once and refuses replay with same nonce.
        let now_ms = 500_000u64;
        let att = HostAttestation::sign(&key_a, "world-a", 1, policy_digest, true, now_ms, 60_000)
            .map_err(|err| TestCaseError::fail(format!("att sign failed: {err}")))?;
        let frame = CrossWorldFrame::sign(&key_a, att, "world-b", "alice", nonce_1, payload.clone())
            .map_err(|err| TestCaseError::fail(format!("frame sign failed: {err}")))?;

        let delivered = router
            .dispatch_cross_world_frame(&frame, CarrierKind::IrohQuic, now_ms)
            .map_err(|err| TestCaseError::fail(format!("dispatch failed: {err}")))?;
        prop_assert_eq!(delivered.target_world_id, "world-b");
        prop_assert_eq!(delivered.payload, payload);
        prop_assert_eq!(router.delivered_effects().len(), 1);

        // Replaying the exact same frame/nonce must fail.
        prop_assert!(router
            .dispatch_cross_world_frame(&frame, CarrierKind::IrohQuic, now_ms)
            .is_err());
    }
}
