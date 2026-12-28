#![allow(missing_docs)]

use ed25519_dalek::SigningKey;
use id_worlds::multi_node_session::trust::{
    CROSS_WORLD_FRAME_DOMAIN, CrossHostTrustError, CrossHostTrustPolicy, CrossHostTrustStore,
    CrossWorldFrame, DEFAULT_MAX_ATTESTATION_TTL_MS, DEFAULT_MAX_CLOCK_SKEW_MS,
    HOST_ATTESTATION_DOMAIN, HostAttestation,
};
use id_worlds::multi_transport::{AsymmetricRoutePolicy, CarrierKind};
use proptest::prelude::*;

fn non_empty_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}".prop_map(|s| s)
}

fn https_route_policy() -> AsymmetricRoutePolicy {
    AsymmetricRoutePolicy {
        min_carrier: CarrierKind::Https,
        read_carrier: CarrierKind::Https,
        write_carrier: CarrierKind::Https,
    }
}

proptest! {
    #[test]
    fn host_attestation_sign_and_verify_roundtrip(
        seed in any::<[u8; 32]>(),
        world_id in non_empty_id(),
        epoch in 0u64..10_000u64,
        policy_digest in any::<[u8; 32]>(),
        cross_world_write_allowed in any::<bool>(),
        issued_at_ms in 1_000_000u64..2_000_000_000u64,
        ttl_ms in 1u64..=DEFAULT_MAX_ATTESTATION_TTL_MS,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let att_res = HostAttestation::sign(
            &key,
            world_id.clone(),
            epoch,
            policy_digest,
            cross_world_write_allowed,
            issued_at_ms,
            ttl_ms,
        );
        prop_assert!(att_res.is_ok());
        if let Ok(att) = att_res {
            prop_assert!(att.canonical_signing_bytes().starts_with(HOST_ATTESTATION_DOMAIN));
            prop_assert_eq!(att.expires_at_ms(), issued_at_ms.saturating_add(ttl_ms));
            prop_assert!(att.verify_signature().is_ok());

            let mut policy = CrossHostTrustPolicy::default();
            prop_assert!(policy.pin_host(att.host_key, "host-a").is_ok());
            prop_assert!(policy.is_pinned(&att.host_key));

            let mut store = CrossHostTrustStore::new(policy);
            prop_assert!(store.verify_attestation(&att, issued_at_ms).is_ok());
            prop_assert_eq!(store.highest_epoch(&att.host_key, &world_id), Some(epoch));
        }
    }

    #[test]
    fn host_attestation_rejects_unpinned_tampered_expired_and_future_skew(
        seed in any::<[u8; 32]>(),
        world_id in non_empty_id(),
        epoch in 1u64..1_000u64,
        issued_at_ms in 100_000u64..1_000_000u64,
        ttl_ms in 100u64..=60_000u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let att_res = HostAttestation::sign(
            &key,
            world_id,
            epoch,
            [7u8; 32],
            true,
            issued_at_ms,
            ttl_ms,
        );
        prop_assert!(att_res.is_ok());
        if let Ok(att) = att_res {
            // Unpinned host fails closed.
            let mut unpinned_store = CrossHostTrustStore::new(CrossHostTrustPolicy::default());
            prop_assert!(matches!(
                unpinned_store.verify_attestation(&att, issued_at_ms),
                Err(CrossHostTrustError::UnpinnedHost)
            ));

            // Pinned store checks expiry and forward clock skew.
            let mut policy = CrossHostTrustPolicy::default();
            prop_assert!(policy.pin_host(att.host_key, "host-a").is_ok());
            let mut store = CrossHostTrustStore::new(policy);

            let expired_now = issued_at_ms.saturating_add(ttl_ms);
            prop_assert!(matches!(
                store.verify_attestation(&att, expired_now),
                Err(CrossHostTrustError::Expired { .. })
            ), "expected variant match");

            let too_early = issued_at_ms.saturating_sub(DEFAULT_MAX_CLOCK_SKEW_MS + 1);
            prop_assert!(matches!(
                store.verify_attestation(&att, too_early),
                Err(CrossHostTrustError::IssuedInFuture { .. })
            ), "expected variant match");

            // Tampering with signature fails verification.
            let mut tampered = att;
            tampered.signature[0] ^= 0xFF;
            prop_assert!(matches!(
                store.verify_attestation(&tampered, issued_at_ms),
                Err(CrossHostTrustError::InvalidSignature)
            ));
        }
    }

    #[test]
    fn trust_store_enforces_monotonic_epochs(
        seed in any::<[u8; 32]>(),
        world_id in non_empty_id(),
        high_epoch in 1u64..5_000u64,
        drop_by in 1u64..100u64,
        issued_at_ms in 100_000u64..1_000_000u64,
    ) {
        let low_epoch = high_epoch.saturating_sub(drop_by);
        prop_assume!(low_epoch < high_epoch);

        let key = SigningKey::from_bytes(&seed);
        let high = HostAttestation::sign(&key, world_id.clone(), high_epoch, [1u8; 32], true, issued_at_ms, 60_000);
        let low = HostAttestation::sign(&key, world_id, low_epoch, [1u8; 32], true, issued_at_ms, 60_000);
        prop_assert!(high.is_ok());
        prop_assert!(low.is_ok());

        if let (Ok(high_att), Ok(low_att)) = (high, low) {
            let mut policy = CrossHostTrustPolicy::default();
            prop_assert!(policy.pin_host(high_att.host_key, "host-a").is_ok());
            let mut store = CrossHostTrustStore::new(policy);

            prop_assert!(store.verify_attestation(&high_att, issued_at_ms).is_ok());
            prop_assert!(matches!(
                store.verify_attestation(&low_att, issued_at_ms),
                Err(CrossHostTrustError::EpochRegression { .. })
            ), "expected variant match");
        }
    }

    #[test]
    fn cross_world_frame_enforces_distinct_worlds_and_monotonic_nonces(
        seed in any::<[u8; 32]>(),
        src_world in non_empty_id(),
        dst_world in non_empty_id(),
        participant in non_empty_id(),
        nonce1 in 1u64..10_000u64,
        delta in 1u64..1_000u64,
        payload in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        prop_assume!(src_world != dst_world);
        let key = SigningKey::from_bytes(&seed);
        let now_ms = 500_000u64;
        let att_res = HostAttestation::sign(&key, src_world.clone(), 1, [9u8; 32], true, now_ms, 60_000);
        prop_assert!(att_res.is_ok());

        if let Ok(att) = att_res {
            let mut policy = CrossHostTrustPolicy::default();
            prop_assert!(policy.pin_host(att.host_key, "host-a").is_ok());
            let mut store = CrossHostTrustStore::new(policy);
            let route = https_route_policy();

            let f1_res = CrossWorldFrame::sign(&key, att.clone(), dst_world.clone(), participant.clone(), nonce1, payload.clone());
            prop_assert!(f1_res.is_ok());
            if let Ok(f1) = f1_res {
                prop_assert!(f1.canonical_signing_bytes().starts_with(CROSS_WORLD_FRAME_DOMAIN));
                prop_assert!(f1.verify_frame_signature().is_ok());
                prop_assert!(store.verify_cross_world_frame(&f1, true, CarrierKind::Https, &route, now_ms).is_ok());
                prop_assert_eq!(store.last_nonce(&att.host_key, &src_world, &dst_world), Some(nonce1));

                // Replaying the same nonce fails closed.
                prop_assert!(store.verify_cross_world_frame(&f1, true, CarrierKind::Https, &route, now_ms).is_err());

                // Strictly higher nonce succeeds.
                let nonce2 = nonce1.saturating_add(delta);
                let f2_res = CrossWorldFrame::sign(&key, att.clone(), dst_world.clone(), participant.clone(), nonce2, payload.clone());
                prop_assert!(f2_res.is_ok());
                if let Ok(f2) = f2_res {
                    prop_assert!(store.verify_cross_world_frame(&f2, true, CarrierKind::Https, &route, now_ms).is_ok());
                    prop_assert_eq!(store.last_nonce(&att.host_key, &src_world, &dst_world), Some(nonce2));
                }
            }

            // Same-world frame is rejected.
            let same_res = CrossWorldFrame::sign(&key, att, src_world, participant, nonce1.saturating_add(delta + 1), payload);
            prop_assert!(same_res.is_ok());
            if let Ok(same_frame) = same_res {
                prop_assert!(matches!(
                    store.verify_cross_world_frame(&same_frame, true, CarrierKind::Https, &route, now_ms),
                    Err(CrossHostTrustError::SameWorldCrossFrame { .. })
                ), "expected variant match");
            }
        }
    }

    #[test]
    fn host_attestation_rejects_empty_world_or_zero_ttl(
        seed in any::<[u8; 32]>(),
        spaces in "[ \t\n]{0,6}",
        issued_at_ms in 0u64..1_000_000u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        prop_assert!(matches!(
            HostAttestation::sign(&key, spaces, 1, [0u8; 32], false, issued_at_ms, 1_000),
            Err(CrossHostTrustError::EmptyField { field: "world_id" })
        ), "expected variant match");
        prop_assert!(matches!(
            HostAttestation::sign(&key, "world-1", 1, [0u8; 32], false, issued_at_ms, 0),
            Err(CrossHostTrustError::InvalidTtl { ttl_ms: 0, .. })
        ), "expected variant match");
    }
}
