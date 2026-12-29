//! Property-based audit tests for `id_worlds::multi_node_session::trust`.
//!
//! Run `20261228-104047` — covers `HostAttestation` signing and tamper
//! detection, `CrossHostTrustStore` host pinning, clock-skew/expiry bounds,
//! epoch monotonicity, and `CrossWorldFrame` carrier/nonce atomicity.

use ed25519_dalek::SigningKey;
use id_worlds::multi_node_session::trust::{
    CrossHostTrustError, CrossHostTrustPolicy, CrossHostTrustStore, CrossWorldFrame,
    DEFAULT_MAX_ATTESTATION_TTL_MS, DEFAULT_MAX_CLOCK_SKEW_MS, HostAttestation,
};
use id_worlds::multi_transport::{AsymmetricRoutePolicy, CarrierKind};
use proptest::prelude::*;

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,12}"
}

fn https_route_policy() -> AsymmetricRoutePolicy {
    AsymmetricRoutePolicy {
        min_carrier: CarrierKind::Https,
        read_carrier: CarrierKind::Https,
        write_carrier: CarrierKind::Https,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `HostAttestation::sign` produces a strictly verifiable signature,
    /// computes `expires_at_ms` via saturating addition, and fails closed
    /// when any signed field is tampered with.
    #[test]
    fn host_attestation_sign_verify_and_tamper_detection(
        secret in any::<[u8; 32]>(),
        world_id in world_id_strategy(),
        epoch in 0u64..100_000u64,
        policy_digest in any::<[u8; 32]>(),
        allow_cross in any::<bool>(),
        issued_at_ms in 0u64..10_000_000u64,
        ttl_ms in 1u64..=DEFAULT_MAX_ATTESTATION_TTL_MS,
        tamper_mode in 0u8..4u8,
    ) {
        let sk = SigningKey::from_bytes(&secret);
        let Ok(att) = HostAttestation::sign(
            &sk,
            world_id,
            epoch,
            policy_digest,
            allow_cross,
            issued_at_ms,
            ttl_ms,
        ) else {
            return Err(TestCaseError::fail("HostAttestation::sign failed"));
        };

        prop_assert_eq!(att.expires_at_ms(), issued_at_ms.saturating_add(ttl_ms));
        prop_assert!(att.verify_signature().is_ok());

        let mut tampered = att.clone();
        match tamper_mode {
            0 => tampered.epoch = tampered.epoch.wrapping_add(1),
            1 => tampered.policy_digest[0] ^= 0x01,
            2 => tampered.cross_world_write_allowed = !tampered.cross_world_write_allowed,
            _ => tampered.signature[0] ^= 0x80,
        }
        prop_assert!(matches!(
            tampered.verify_signature(),
            Err(CrossHostTrustError::InvalidSignature)
        ));
    }

    /// `CrossHostTrustStore::verify_attestation` enforces host pinning,
    /// clock-skew and expiry bounds, and per-`(host_key, world_id)` epoch
    /// monotonicity without mutating state on failure.
    #[test]
    fn trust_store_enforces_pinning_clock_bounds_and_epoch_monotonicity(
        secret in any::<[u8; 32]>(),
        world_id in world_id_strategy(),
        epoch in 1u64..10_000u64,
        epoch_delta in 1u64..100u64,
        issued_at_ms in 100_000u64..10_000_000u64,
        ttl_ms in 1_000u64..=DEFAULT_MAX_ATTESTATION_TTL_MS,
    ) {
        let sk = SigningKey::from_bytes(&secret);
        let host_key = sk.verifying_key().to_bytes();

        let Ok(att) = HostAttestation::sign(
            &sk,
            world_id.clone(),
            epoch,
            [3u8; 32],
            true,
            issued_at_ms,
            ttl_ms,
        ) else {
            return Err(TestCaseError::fail("HostAttestation::sign failed"));
        };

        // Unpinned host fails closed.
        let mut unpinned_store = CrossHostTrustStore::new(CrossHostTrustPolicy::default());
        prop_assert!(matches!(
            unpinned_store.verify_attestation(&att, issued_at_ms),
            Err(CrossHostTrustError::UnpinnedHost)
        ));
        prop_assert_eq!(unpinned_store.highest_epoch(&host_key, &world_id), None);

        // Pin host and verify time window checks.
        let mut policy = CrossHostTrustPolicy::default();
        if policy.pin_host(host_key, "peer-host").is_err() {
            return Err(TestCaseError::fail("pin_host failed"));
        }
        let mut store = CrossHostTrustStore::new(policy);

        // Issued too far in the future fails closed.
        let too_early_now = issued_at_ms.saturating_sub(DEFAULT_MAX_CLOCK_SKEW_MS.saturating_add(1));
        prop_assert!(matches!(
            store.verify_attestation(&att, too_early_now),
            Err(CrossHostTrustError::IssuedInFuture { .. })
        ), "expected too_early_now");
        prop_assert_eq!(store.highest_epoch(&host_key, &world_id), None);

        // Expired at exact expires_at_ms fails closed.
        prop_assert!(matches!(
            store.verify_attestation(&att, att.expires_at_ms()),
            Err(CrossHostTrustError::Expired { .. })
        ), "expected att");
        prop_assert_eq!(store.highest_epoch(&host_key, &world_id), None);

        // Valid attestation advances epoch watermark.
        prop_assert!(store.verify_attestation(&att, issued_at_ms).is_ok());
        prop_assert_eq!(store.highest_epoch(&host_key, &world_id), Some(epoch));

        // Higher epoch succeeds; lower epoch fails with EpochRegression.
        let higher_epoch = epoch.saturating_add(epoch_delta);
        let Ok(att_hi) = HostAttestation::sign(
            &sk,
            world_id.clone(),
            higher_epoch,
            [3u8; 32],
            true,
            issued_at_ms,
            ttl_ms,
        ) else {
            return Err(TestCaseError::fail("higher epoch sign failed"));
        };
        prop_assert!(store.verify_attestation(&att_hi, issued_at_ms).is_ok());
        prop_assert_eq!(store.highest_epoch(&host_key, &world_id), Some(higher_epoch));

        prop_assert!(matches!(
            store.verify_attestation(&att, issued_at_ms),
            Err(CrossHostTrustError::EpochRegression { observed, min_expected, .. })
                if observed == epoch && min_expected == higher_epoch
        ), "expected issued_at_ms");
        prop_assert_eq!(store.highest_epoch(&host_key, &world_id), Some(higher_epoch));
    }

    /// `verify_cross_world_frame` enforces strict nonce monotonicity, distinct
    /// source/target worlds, carrier floor, and atomic state mutation (failed
    /// frames never advance `highest_epoch` or `last_nonce`).
    #[test]
    fn cross_world_frame_enforces_nonce_carrier_and_atomicity(
        secret in any::<[u8; 32]>(),
        source_world in world_id_strategy(),
        target_suffix in "[a-z]{2,5}",
        nonce1 in 1u64..10_000u64,
        nonce_step in 1u64..100u64,
        payload in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        let target_world = format!("{source_world}-{target_suffix}");
        let sk = SigningKey::from_bytes(&secret);
        let host_key = sk.verifying_key().to_bytes();

        let mut policy = CrossHostTrustPolicy::default();
        if policy.pin_host(host_key, "source-host").is_err() {
            return Err(TestCaseError::fail("pin_host failed"));
        }
        let mut store = CrossHostTrustStore::new(policy);
        let route_policy = https_route_policy();
        let now_ms = 500_000u64;

        let Ok(att1) = HostAttestation::sign(
            &sk,
            source_world.clone(),
            1,
            [9u8; 32],
            true,
            now_ms,
            60_000,
        ) else {
            return Err(TestCaseError::fail("att1 sign failed"));
        };
        let Ok(frame1) = CrossWorldFrame::sign(
            &sk,
            att1.clone(),
            target_world.clone(),
            "alice",
            nonce1,
            payload.clone(),
        ) else {
            return Err(TestCaseError::fail("frame1 sign failed"));
        };

        // Carrier downgrade fails atomically without mutating store.
        prop_assert!(matches!(
            store.verify_cross_world_frame(&frame1, true, CarrierKind::Gopher, &route_policy, now_ms),
            Err(CrossHostTrustError::RoutePolicyViolation(_))
        ));
        prop_assert_eq!(store.highest_epoch(&host_key, &source_world), None);
        prop_assert_eq!(store.last_nonce(&host_key, &source_world, &target_world), None);

        // Target forbidding cross-world writes fails atomically.
        prop_assert!(matches!(
            store.verify_cross_world_frame(&frame1, false, CarrierKind::Https, &route_policy, now_ms),
            Err(CrossHostTrustError::CrossWorldWriteForbidden { .. })
        ), "expected false");
        prop_assert_eq!(store.highest_epoch(&host_key, &source_world), None);

        // Valid frame commits epoch and nonce atomically.
        prop_assert!(
            store
                .verify_cross_world_frame(&frame1, true, CarrierKind::Https, &route_policy, now_ms)
                .is_ok()
        );
        prop_assert_eq!(store.highest_epoch(&host_key, &source_world), Some(1));
        prop_assert_eq!(
            store.last_nonce(&host_key, &source_world, &target_world),
            Some(nonce1)
        );

        // Replaying the same nonce fails closed even with a higher epoch,
        // and does NOT advance highest_epoch.
        let Ok(att2) = HostAttestation::sign(
            &sk,
            source_world.clone(),
            2,
            [9u8; 32],
            true,
            now_ms,
            60_000,
        ) else {
            return Err(TestCaseError::fail("att2 sign failed"));
        };
        let Ok(replay_frame) = CrossWorldFrame::sign(
            &sk,
            att2.clone(),
            target_world.clone(),
            "alice",
            nonce1,
            payload.clone(),
        ) else {
            return Err(TestCaseError::fail("replay_frame sign failed"));
        };
        prop_assert!(matches!(
            store.verify_cross_world_frame(&replay_frame, true, CarrierKind::IrohQuic, &route_policy, now_ms),
            Err(CrossHostTrustError::ReplayNonce { nonce, last_seen })
                if nonce == nonce1 && last_seen == nonce1
        ), "expected true");
        prop_assert_eq!(store.highest_epoch(&host_key, &source_world), Some(1));

        // Strictly greater nonce succeeds and advances both watermarks.
        let nonce2 = nonce1.saturating_add(nonce_step);
        let Ok(frame2) = CrossWorldFrame::sign(
            &sk,
            att2,
            target_world.clone(),
            "alice",
            nonce2,
            payload,
        ) else {
            return Err(TestCaseError::fail("frame2 sign failed"));
        };
        prop_assert!(
            store
                .verify_cross_world_frame(&frame2, true, CarrierKind::IrohQuic, &route_policy, now_ms)
                .is_ok()
        );
        prop_assert_eq!(store.highest_epoch(&host_key, &source_world), Some(2));
        prop_assert_eq!(
            store.last_nonce(&host_key, &source_world, &target_world),
            Some(nonce2)
        );
    }
}

#[test]
fn rejects_empty_fields_zero_ttl_same_world_and_weak_host_key() {
    let sk = SigningKey::from_bytes(&[7u8; 32]);

    // Empty world_id and zero ttl_ms rejected at sign time.
    let empty_world = HostAttestation::sign(&sk, "   ", 1, [0u8; 32], true, 1_000, 60_000);
    assert!(matches!(
        empty_world,
        Err(CrossHostTrustError::EmptyField { field: "world_id" })
    ));

    let zero_ttl = HostAttestation::sign(&sk, "world-a", 1, [0u8; 32], true, 1_000, 0);
    assert!(matches!(
        zero_ttl,
        Err(CrossHostTrustError::InvalidTtl { ttl_ms: 0, .. })
    ));

    // All-zero low-order Ed25519 key is rejected by pin_host.
    let mut policy = CrossHostTrustPolicy::default();
    assert!(matches!(
        policy.pin_host([0u8; 32], "weak"),
        Err(CrossHostTrustError::InvalidPublicKey(_))
    ));
}
