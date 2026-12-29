//! Property-based tests for `multi_node_session::{mod, router, trust}`
//! (Wave 5 #10 audit, Refs #20785).

#![allow(missing_docs)]

use ed25519_dalek::SigningKey;
use id_worlds::multi_node_session::{
    CROSS_WORLD_FRAME_DOMAIN, CrossHostTrustError, CrossHostTrustPolicy, CrossHostTrustStore,
    CrossWorldFrame, HOST_ATTESTATION_DOMAIN, HostAttestation,
};
use id_worlds::multi_transport::{AsymmetricRoutePolicy, CarrierKind};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_host_attestation_pinning_epoch_monotonicity_and_ttl(
        key_bytes in any::<[u8; 32]>(),
        world_id in "[a-z][a-z0-9_-]{0,20}",
        epoch in 1u64..1000u64,
        policy_digest in any::<[u8; 32]>(),
        issued_at_ms in 100_000u64..1_000_000_000u64,
        ttl_ms in 1_000u64..3_600_000u64,
    ) {
        prop_assert!(!HOST_ATTESTATION_DOMAIN.is_empty());
        prop_assert!(!CROSS_WORLD_FRAME_DOMAIN.is_empty());

        let key = SigningKey::from_bytes(&key_bytes);
        let host_key = key.verifying_key().to_bytes();

        // Zero TTL and blank world_id must fail at sign time.
        prop_assert!(matches!(
            HostAttestation::sign(&key, "   ", epoch, policy_digest, true, issued_at_ms, ttl_ms),
            Err(CrossHostTrustError::EmptyField { field: "world_id" })
        ), "expected Err");
        prop_assert!(matches!(
            HostAttestation::sign(&key, &world_id, epoch, policy_digest, true, issued_at_ms, 0),
            Err(CrossHostTrustError::InvalidTtl { .. })
        ), "expected Err");

        let Ok(att) = HostAttestation::sign(
            &key,
            world_id.clone(),
            epoch,
            policy_digest,
            true,
            issued_at_ms,
            ttl_ms,
        ) else {
            prop_assert!(false, "valid HostAttestation::sign must succeed");
            return Ok(());
        };
        prop_assert_eq!(att.expires_at_ms(), issued_at_ms.saturating_add(ttl_ms));
        prop_assert!(att.verify_signature().is_ok());

        // Unpinned host must fail closed.
        let mut unpinned_store = CrossHostTrustStore::new(CrossHostTrustPolicy::default());
        prop_assert!(unpinned_store.verify_attestation(&att, issued_at_ms).is_err());

        // Pinned host succeeds at issued_at_ms and records highest_epoch.
        let mut policy = CrossHostTrustPolicy::default();
        prop_assert!(policy.pin_host(host_key, "remote-a").is_ok());
        prop_assert!(policy.is_pinned(&host_key));
        let mut store = CrossHostTrustStore::new(policy);
        prop_assert!(store.verify_attestation(&att, issued_at_ms).is_ok());
        prop_assert_eq!(store.highest_epoch(&host_key, &world_id), Some(epoch));

        // Expired timestamp must be refused.
        let expired_at = att.expires_at_ms().saturating_add(1);
        prop_assert!(store.verify_attestation(&att, expired_at).is_err());

        // Regressed epoch must be refused.
        let Ok(older) = HostAttestation::sign(
            &key,
            world_id,
            epoch - 1,
            policy_digest,
            true,
            issued_at_ms,
            ttl_ms,
        ) else {
            prop_assert!(false, "older attestation sign must succeed");
            return Ok(());
        };
        prop_assert!(store.verify_attestation(&older, issued_at_ms).is_err());
    }

    #[test]
    fn prop_cross_world_frame_nonce_monotonic_same_world_and_tamper_rejected(
        key_bytes in any::<[u8; 32]>(),
        src_world in "[a-z][a-z0-9_-]{0,16}",
        participant_id in "[a-z][a-z0-9_-]{0,16}",
        payload in prop::collection::vec(any::<u8>(), 1..48),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let host_key = key.verifying_key().to_bytes();
        let dst_world = format!("{src_world}-dst");
        let now_ms = 1_000_000u64;

        let Ok(att) = HostAttestation::sign(
            &key,
            src_world.clone(),
            1,
            [0x42u8; 32],
            true,
            now_ms,
            60_000,
        ) else {
            prop_assert!(false, "attestation sign must succeed");
            return Ok(());
        };

        let mut policy = CrossHostTrustPolicy::default();
        prop_assert!(policy.pin_host(host_key, "src-host").is_ok());
        let mut store = CrossHostTrustStore::new(policy);
        let route_policy = AsymmetricRoutePolicy {
            min_carrier: CarrierKind::Https,
            read_carrier: CarrierKind::Https,
            write_carrier: CarrierKind::Https,
        };

        // Same-world frame must be refused with SameWorldCrossFrame.
        let Ok(same_world) = CrossWorldFrame::sign(
            &key,
            att.clone(),
            src_world.clone(),
            participant_id.clone(),
            1,
            payload.clone(),
        ) else {
            prop_assert!(false, "same_world frame sign must succeed");
            return Ok(());
        };
        prop_assert!(matches!(
            store.verify_cross_world_frame(&same_world, true, CarrierKind::Https, &route_policy, now_ms),
            Err(CrossHostTrustError::SameWorldCrossFrame { .. })
        ), "expected Err");

        // Valid cross-world frame with nonce 1 succeeds when target allows writes, fails when disallowed.
        let Ok(frame1) = CrossWorldFrame::sign(
            &key,
            att.clone(),
            dst_world.clone(),
            participant_id.clone(),
            1,
            payload.clone(),
        ) else {
            prop_assert!(false, "frame1 sign must succeed");
            return Ok(());
        };
        prop_assert!(
            store
                .verify_cross_world_frame(&frame1, false, CarrierKind::Https, &route_policy, now_ms)
                .is_err()
        );
        prop_assert!(
            store
                .verify_cross_world_frame(&frame1, true, CarrierKind::Https, &route_policy, now_ms)
                .is_ok()
        );

        // Replaying nonce 1 must fail.
        prop_assert!(
            store
                .verify_cross_world_frame(&frame1, true, CarrierKind::Https, &route_policy, now_ms)
                .is_err()
        );

        // Tampering payload on nonce 2 must fail signature check without advancing nonce.
        let Ok(mut frame2) = CrossWorldFrame::sign(
            &key,
            att,
            dst_world,
            participant_id,
            2,
            payload,
        ) else {
            prop_assert!(false, "frame2 sign must succeed");
            return Ok(());
        };
        frame2.payload[0] ^= 0xFF;
        prop_assert!(
            store
                .verify_cross_world_frame(&frame2, true, CarrierKind::Https, &route_policy, now_ms)
                .is_err()
        );
    }
}
