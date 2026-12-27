//! Additive property-based tests for `id_worlds::multi_node_session::trust` and
//! `id_worlds::multi_node_session::router` (Run `20261224-203838`, Rank #6).

use ed25519_dalek::SigningKey;
use id_worlds::multi_node_session::router::{MultiNodeSessionError, MultiNodeSessionRouter};
use id_worlds::multi_node_session::trust::{
    CrossHostTrustError, CrossHostTrustPolicy, CrossHostTrustStore, CrossWorldFrame,
    DEFAULT_MAX_ATTESTATION_TTL_MS, DEFAULT_MAX_CLOCK_SKEW_MS, HostAttestation,
};
use id_worlds::multi_transport::{AsymmetricRoutePolicy, CarrierKind};
use proptest::prelude::*;

fn https_policy() -> AsymmetricRoutePolicy {
    AsymmetricRoutePolicy {
        min_carrier: CarrierKind::Https,
        read_carrier: CarrierKind::Https,
        write_carrier: CarrierKind::Https,
    }
}

proptest! {
    #[test]
    fn trust_store_enforces_pinning_epoch_monotonicity_and_ttl_bounds(
        seed in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        world_id in "[a-z][a-z0-9_-]{1,16}",
        epoch_low in 1u64..1_000_000u64,
        epoch_step in 1u64..1_000u64,
        issued_at_ms in 100_000u64..10_000_000u64,
        ttl_ms in 1_000u64..=DEFAULT_MAX_ATTESTATION_TTL_MS,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let host_key = key.verifying_key().to_bytes();

        let mut policy = CrossHostTrustPolicy::default();
        prop_assert!(policy.pin_host([0u8; 32], "weak").is_err());

        let Ok(att_low) = HostAttestation::sign(
            &key,
            &world_id,
            epoch_low,
            policy_digest,
            true,
            issued_at_ms,
            ttl_ms,
        ) else {
            return Err(TestCaseError::fail("HostAttestation::sign failed"));
        };

        // Unpinned host fails closed.
        let mut unpinned_store = CrossHostTrustStore::new(policy.clone());
        prop_assert!(unpinned_store.verify_attestation(&att_low, issued_at_ms).is_err());
        prop_assert_eq!(unpinned_store.highest_epoch(&host_key, &world_id), None);

        // Pin host and verify monotonic epoch progression.
        if policy.pin_host(host_key, "host-a").is_err() {
            return Err(TestCaseError::fail("pin_host rejected valid Ed25519 key"));
        }
        prop_assert!(policy.is_pinned(&host_key));
        let mut store = CrossHostTrustStore::new(policy);

        // Expired attestation fails closed.
        let expired_now = att_low.expires_at_ms().saturating_add(1);
        prop_assert!(store.verify_attestation(&att_low, expired_now).is_err());

        // Far-future issued_at_ms beyond clock skew fails closed.
        let skew_now = issued_at_ms.saturating_sub(DEFAULT_MAX_CLOCK_SKEW_MS.saturating_add(1));
        if issued_at_ms > DEFAULT_MAX_CLOCK_SKEW_MS {
            prop_assert!(store.verify_attestation(&att_low, skew_now).is_err());
        }

        // Valid verification advances highest_epoch.
        prop_assert_eq!(store.verify_attestation(&att_low, issued_at_ms), Ok(()));
        prop_assert_eq!(store.highest_epoch(&host_key, &world_id), Some(epoch_low));

        // Higher epoch succeeds; regressed epoch fails closed.
        let epoch_high = epoch_low.saturating_add(epoch_step);
        let Ok(att_high) = HostAttestation::sign(
            &key,
            &world_id,
            epoch_high,
            policy_digest,
            true,
            issued_at_ms,
            ttl_ms,
        ) else {
            return Err(TestCaseError::fail("HostAttestation::sign(high) failed"));
        };
        prop_assert_eq!(store.verify_attestation(&att_high, issued_at_ms), Ok(()));
        prop_assert_eq!(store.highest_epoch(&host_key, &world_id), Some(epoch_high));
        prop_assert!(store.verify_attestation(&att_low, issued_at_ms).is_err());
        prop_assert_eq!(store.highest_epoch(&host_key, &world_id), Some(epoch_high));
    }

    #[test]
    fn cross_world_frame_enforces_distinct_worlds_nonce_monotonicity_and_carrier_floor(
        seed in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 1..48),
        nonce1 in 1u64..100_000u64,
        nonce_step in 1u64..100u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let host_key = key.verifying_key().to_bytes();
        let now_ms = 500_000u64;

        let mut policy = CrossHostTrustPolicy::default();
        if policy.pin_host(host_key, "src-host").is_err() {
            return Err(TestCaseError::fail("pin_host failed"));
        }
        let mut store = CrossHostTrustStore::new(policy);
        let route_policy = https_policy();

        let Ok(att) = HostAttestation::sign(
            &key,
            "world-src",
            1,
            policy_digest,
            true,
            now_ms,
            60_000,
        ) else {
            return Err(TestCaseError::fail("HostAttestation::sign failed"));
        };

        // Same-world frame fails closed.
        let Ok(same_world) = CrossWorldFrame::sign(
            &key,
            att.clone(),
            "world-src",
            "alice",
            nonce1,
            payload.clone(),
        ) else {
            return Err(TestCaseError::fail("CrossWorldFrame::sign(same) failed"));
        };
        prop_assert!(matches!(
            store.verify_cross_world_frame(&same_world, true, CarrierKind::Https, &route_policy, now_ms),
            Err(CrossHostTrustError::SameWorldCrossFrame { .. })
        ), "assertion failed");

        let Ok(frame1) = CrossWorldFrame::sign(
            &key,
            att.clone(),
            "world-dst",
            "alice",
            nonce1,
            payload.clone(),
        ) else {
            return Err(TestCaseError::fail("CrossWorldFrame::sign(1) failed"));
        };

        // Carrier downgrade fails without mutating last_nonce.
        prop_assert!(store
            .verify_cross_world_frame(&frame1, true, CarrierKind::Telnet, &route_policy, now_ms)
            .is_err());
        prop_assert_eq!(store.last_nonce(&host_key, "world-src", "world-dst"), None);

        // Forbidden target write fails without mutating last_nonce.
        prop_assert!(store
            .verify_cross_world_frame(&frame1, false, CarrierKind::Https, &route_policy, now_ms)
            .is_err());
        prop_assert_eq!(store.last_nonce(&host_key, "world-src", "world-dst"), None);

        // Valid frame1 succeeds and records nonce1.
        prop_assert_eq!(
            store.verify_cross_world_frame(&frame1, true, CarrierKind::Https, &route_policy, now_ms),
            Ok(())
        );
        prop_assert_eq!(store.last_nonce(&host_key, "world-src", "world-dst"), Some(nonce1));

        // Replay of frame1 fails closed.
        prop_assert!(store
            .verify_cross_world_frame(&frame1, true, CarrierKind::Https, &route_policy, now_ms)
            .is_err());

        // Tampered payload fails closed.
        let nonce2 = nonce1.saturating_add(nonce_step);
        let Ok(mut tampered) = CrossWorldFrame::sign(
            &key,
            att.clone(),
            "world-dst",
            "alice",
            nonce2,
            payload.clone(),
        ) else {
            return Err(TestCaseError::fail("CrossWorldFrame::sign(tampered) failed"));
        };
        if let Some(first) = tampered.payload.first_mut() {
            *first ^= 0xFF;
        }
        prop_assert!(store
            .verify_cross_world_frame(&tampered, true, CarrierKind::Https, &route_policy, now_ms)
            .is_err());
        prop_assert_eq!(store.last_nonce(&host_key, "world-src", "world-dst"), Some(nonce1));

        // Higher valid nonce2 succeeds.
        let Ok(frame2) = CrossWorldFrame::sign(&key, att, "world-dst", "alice", nonce2, payload)
        else {
            return Err(TestCaseError::fail("CrossWorldFrame::sign(2) failed"));
        };
        prop_assert_eq!(
            store.verify_cross_world_frame(&frame2, true, CarrierKind::Https, &route_policy, now_ms),
            Ok(())
        );
        prop_assert_eq!(store.last_nonce(&host_key, "world-src", "world-dst"), Some(nonce2));
    }

    #[test]
    fn router_enforces_world_capability_isolation_and_independent_resume(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        cap_a in any::<[u8; 32]>(),
        cap_b in any::<[u8; 32]>(),
        participant in "[a-z][a-z0-9_-]{1,12}",
    ) {
        prop_assume!(cap_a != cap_b);
        let key_a = SigningKey::from_bytes(&seed_a).verifying_key().to_bytes();
        let key_b = SigningKey::from_bytes(&seed_b).verifying_key().to_bytes();

        let mut policy = CrossHostTrustPolicy::default();
        if policy.pin_host(key_a, "host-a").is_err() || policy.pin_host(key_b, "host-b").is_err() {
            return Err(TestCaseError::fail("pin_host failed"));
        }
        let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(policy));

        if router
            .register_world_authority("world-a", key_a, true, https_policy())
            .is_err()
            || router
                .register_world_authority("world-b", key_b, true, https_policy())
                .is_err()
        {
            return Err(TestCaseError::fail("register_world_authority failed"));
        }

        if router.mint_world_join_cap("world-a", cap_a).is_err()
            || router.mint_world_join_cap("world-b", cap_b).is_err()
        {
            return Err(TestCaseError::fail("mint_world_join_cap failed"));
        }

        // Cross-world capability reuse is rejected.
        prop_assert!(matches!(
            router.mint_world_join_cap("world-b", cap_a),
            Err(MultiNodeSessionError::CrossWorldCapabilityReuse { .. })
        ), "assertion failed");
        prop_assert!(matches!(
            router.attach_participant(&participant, "world-b", cap_a, CarrierKind::Https, "tok-b"),
            Err(MultiNodeSessionError::CrossWorldCapabilityReuse { .. })
        ), "assertion failed");

        // Attach to both worlds independently.
        prop_assert!(router
            .attach_participant(&participant, "world-a", cap_a, CarrierKind::Https, "tok-a")
            .is_ok());
        prop_assert!(router
            .attach_participant(&participant, "world-b", cap_b, CarrierKind::Https, "tok-b")
            .is_ok());
        prop_assert_eq!(router.links_for_participant(&participant).len(), 2);

        // Disconnect world-a leaves world-b connected.
        prop_assert!(router.disconnect_world_link(&participant, "world-a").is_ok());
        let link_a = router.link(&participant, "world-a");
        let link_b = router.link(&participant, "world-b");
        prop_assert!(link_a.is_some_and(|l| !l.connected));
        prop_assert!(link_b.is_some_and(|l| l.connected));

        // Cross-world resume token reuse fails closed.
        prop_assert!(matches!(
            router.resume_world_link(&participant, "world-a", "tok-b", CarrierKind::Https),
            Err(MultiNodeSessionError::CrossWorldCapabilityReuse { .. })
        ), "assertion failed");

        // Valid resume increments resume_count strictly on world-a.
        let Ok(resumed) =
            router.resume_world_link(&participant, "world-a", "tok-a", CarrierKind::Https)
        else {
            return Err(TestCaseError::fail("valid resume_world_link failed"));
        };
        prop_assert!(resumed.connected);
        prop_assert_eq!(resumed.resume_count, 1);
        prop_assert!(router
            .link(&participant, "world-b")
            .is_some_and(|l| l.resume_count == 0));
    }

    #[test]
    fn router_dispatch_cross_world_frame_delivers_only_authorized_effects(
        seed_src in any::<[u8; 32]>(),
        seed_dst in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 1..32),
        nonce in 1u64..100_000u64,
    ) {
        let key_src = SigningKey::from_bytes(&seed_src);
        let pub_src = key_src.verifying_key().to_bytes();
        let pub_dst = SigningKey::from_bytes(&seed_dst).verifying_key().to_bytes();
        let now_ms = 1_000_000u64;

        let mut policy = CrossHostTrustPolicy::default();
        if policy.pin_host(pub_src, "src").is_err() || policy.pin_host(pub_dst, "dst").is_err() {
            return Err(TestCaseError::fail("pin_host failed"));
        }
        let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(policy));

        if router
            .register_world_authority("world-src", pub_src, true, https_policy())
            .is_err()
            || router
                .register_world_authority("world-dst", pub_dst, true, https_policy())
                .is_err()
            || router
                .register_world_authority("world-readonly", pub_dst, false, https_policy())
                .is_err()
        {
            return Err(TestCaseError::fail("register_world_authority failed"));
        }

        let Ok(att) = HostAttestation::sign(
            &key_src,
            "world-src",
            1,
            policy_digest,
            true,
            now_ms,
            60_000,
        ) else {
            return Err(TestCaseError::fail("HostAttestation::sign failed"));
        };

        // Dispatch to read-only target fails closed without delivering an effect.
        let Ok(denied_frame) = CrossWorldFrame::sign(
            &key_src,
            att.clone(),
            "world-readonly",
            "alice",
            nonce,
            payload.clone(),
        ) else {
            return Err(TestCaseError::fail("CrossWorldFrame::sign(readonly) failed"));
        };
        prop_assert!(router
            .dispatch_cross_world_frame(&denied_frame, CarrierKind::Https, now_ms)
            .is_err());
        prop_assert!(router.delivered_effects().is_empty());

        // Dispatch to authorized target succeeds and records exactly one delivered effect.
        let Ok(ok_frame) = CrossWorldFrame::sign(
            &key_src,
            att,
            "world-dst",
            "alice",
            nonce,
            payload.clone(),
        ) else {
            return Err(TestCaseError::fail("CrossWorldFrame::sign(dst) failed"));
        };
        let Ok(delivered) = router.dispatch_cross_world_frame(&ok_frame, CarrierKind::Https, now_ms)
        else {
            return Err(TestCaseError::fail("authorized dispatch_cross_world_frame failed"));
        };
        prop_assert_eq!(delivered.source_world_id, "world-src");
        prop_assert_eq!(delivered.target_world_id, "world-dst");
        prop_assert_eq!(delivered.nonce, nonce);
        prop_assert_eq!(delivered.payload, payload);
        prop_assert_eq!(router.delivered_effects().len(), 1);
    }
}
