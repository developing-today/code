//! Property-based integration audit tests for `id_worlds::multi_node_session::trust`
//! (`pkgs/id/crates/id-worlds/src/multi_node_session/trust.rs`).
//!
//! Covers Ed25519 `HostAttestation` and `CrossWorldFrame` JSON round-trips,
//! strict unknown-field and tamper rejection, TTL/clock-skew/expiry and epoch
//! monotonicity, atomic rollback on rejected cross-world frames, carrier
//! non-downgrade, and per-route strictly monotonic replay-nonce isolation.
//!
//! Refs #20785.

#![allow(missing_docs)]

use ed25519_dalek::SigningKey;
use id_worlds::multi_node_session::trust::{
    CrossHostTrustError, CrossHostTrustPolicy, CrossHostTrustStore, CrossWorldFrame,
    DEFAULT_MAX_ATTESTATION_TTL_MS, DEFAULT_MAX_CLOCK_SKEW_MS, HostAttestation,
};
use id_worlds::multi_transport::{AsymmetricRoutePolicy, CarrierKind};
use proptest::prelude::*;

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,14}"
}

fn https_route_policy() -> AsymmetricRoutePolicy {
    AsymmetricRoutePolicy {
        min_carrier: CarrierKind::Https,
        read_carrier: CarrierKind::Https,
        write_carrier: CarrierKind::Https,
    }
}

fn pinned_store(signing_key: &SigningKey) -> Result<CrossHostTrustStore, TestCaseError> {
    let mut policy = CrossHostTrustPolicy::default();
    policy
        .pin_host(signing_key.verifying_key().to_bytes(), "host-a")
        .map_err(|err| TestCaseError::fail(format!("pin_host failed: {err}")))?;
    Ok(CrossHostTrustStore::new(policy))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn host_attestation_json_roundtrip_and_tamper_rejection(
        key_byte in 1_u8..=250_u8,
        world_id in arb_world_id(),
        epoch in 0_u64..10_000_u64,
        digest in prop::array::uniform32(any::<u8>()),
        allow_write in any::<bool>(),
        issued_at_ms in 100_000_u64..10_000_000_u64,
        ttl_ms in 1_u64..=DEFAULT_MAX_ATTESTATION_TTL_MS,
        flip_idx in 0_usize..64_usize,
    ) {
        let key = SigningKey::from_bytes(&[key_byte; 32]);
        let att = HostAttestation::sign(
            &key,
            world_id,
            epoch,
            digest,
            allow_write,
            issued_at_ms,
            ttl_ms,
        )
        .map_err(|err| TestCaseError::fail(format!("HostAttestation::sign: {err}")))?;

        let json = serde_json::to_string(&att)
            .map_err(|err| TestCaseError::fail(format!("serialize att: {err}")))?;
        let decoded: HostAttestation = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize att: {err}")))?;
        prop_assert_eq!(&decoded, &att);
        prop_assert!(decoded.verify_signature().is_ok());

        // Unknown fields must be rejected by #[serde(deny_unknown_fields)].
        let mut val = serde_json::to_value(&att)
            .map_err(|err| TestCaseError::fail(format!("to_value att: {err}")))?;
        if let Some(obj) = val.as_object_mut() {
            obj.insert("unexpected_extra".to_owned(), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<HostAttestation>(val).is_err());

        // Flipping a signature bit or mutating epoch must fail strict verification.
        let mut bad_sig = att.clone();
        bad_sig.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(
            bad_sig.verify_signature(),
            Err(CrossHostTrustError::InvalidSignature)
        );

        let mut bad_epoch = att;
        bad_epoch.epoch = bad_epoch.epoch.wrapping_add(1);
        prop_assert_eq!(
            bad_epoch.verify_signature(),
            Err(CrossHostTrustError::InvalidSignature)
        );
    }

    #[test]
    fn attestation_ttl_clock_skew_expiry_and_epoch_monotonicity(
        key_byte in 1_u8..=250_u8,
        world_id in arb_world_id(),
        base_epoch in 1_u64..1000_u64,
        delta in 1_u64..50_u64,
        now_ms in 1_000_000_u64..5_000_000_u64,
        ttl_ms in 1_000_u64..=60_000_u64,
    ) {
        let key = SigningKey::from_bytes(&[key_byte; 32]);
        let host_key = key.verifying_key().to_bytes();

        // Unpinned store must reject valid attestation.
        let mut unpinned = CrossHostTrustStore::default();
        let valid_att = HostAttestation::sign(
            &key,
            &world_id,
            base_epoch,
            [1_u8; 32],
            true,
            now_ms,
            ttl_ms,
        )
        .map_err(|err| TestCaseError::fail(format!("sign valid_att: {err}")))?;
        prop_assert_eq!(
            unpinned.verify_attestation(&valid_att, now_ms),
            Err(CrossHostTrustError::UnpinnedHost)
        );

        let mut store = pinned_store(&key)?;

        // TTL exceeding policy max fails closed.
        let over_ttl = HostAttestation::sign(
            &key,
            &world_id,
            base_epoch,
            [1_u8; 32],
            true,
            now_ms,
            DEFAULT_MAX_ATTESTATION_TTL_MS + 1,
        )
        .map_err(|err| TestCaseError::fail(format!("sign over_ttl: {err}")))?;
        prop_assert!(matches!(
            store.verify_attestation(&over_ttl, now_ms),
            Err(CrossHostTrustError::InvalidTtl { .. })
        ), "expected now_ms");

        // Future issuance beyond max_clock_skew_ms fails closed.
        let future_att = HostAttestation::sign(
            &key,
            &world_id,
            base_epoch,
            [1_u8; 32],
            true,
            now_ms + DEFAULT_MAX_CLOCK_SKEW_MS + 1,
            ttl_ms,
        )
        .map_err(|err| TestCaseError::fail(format!("sign future_att: {err}")))?;
        prop_assert!(matches!(
            store.verify_attestation(&future_att, now_ms),
            Err(CrossHostTrustError::IssuedInFuture { .. })
        ), "expected now_ms");

        // Expired at now_ms == expires_at_ms fails closed.
        prop_assert!(matches!(
            store.verify_attestation(&valid_att, valid_att.expires_at_ms()),
            Err(CrossHostTrustError::Expired { .. })
        ), "expected valid_att");

        // Accepting valid_att advances highest_epoch.
        prop_assert!(store.verify_attestation(&valid_att, now_ms).is_ok());
        prop_assert_eq!(store.highest_epoch(&host_key, &world_id), Some(base_epoch));

        // Higher epoch advances watermark; strictly lower epoch fails with EpochRegression.
        let higher = HostAttestation::sign(
            &key,
            &world_id,
            base_epoch + delta,
            [2_u8; 32],
            true,
            now_ms,
            ttl_ms,
        )
        .map_err(|err| TestCaseError::fail(format!("sign higher: {err}")))?;
        prop_assert!(store.verify_attestation(&higher, now_ms).is_ok());
        prop_assert_eq!(
            store.highest_epoch(&host_key, &world_id),
            Some(base_epoch + delta)
        );
        prop_assert!(matches!(
            store.verify_attestation(&valid_att, now_ms),
            Err(CrossHostTrustError::EpochRegression { .. })
        ), "expected now_ms");
        prop_assert_eq!(
            store.highest_epoch(&host_key, &world_id),
            Some(base_epoch + delta)
        );
    }

    #[test]
    fn cross_world_frame_atomic_rollback_on_rejection(
        key_byte in 1_u8..=250_u8,
        source_world in arb_world_id(),
        target_world in arb_world_id(),
        payload in prop::collection::vec(any::<u8>(), 0..32),
        epoch_jump in 1_u64..100_u64,
    ) {
        prop_assume!(source_world != target_world);
        let key = SigningKey::from_bytes(&[key_byte; 32]);
        let host_key = key.verifying_key().to_bytes();
        let mut store = pinned_store(&key)?;
        let route_policy = https_route_policy();
        let now_ms = 2_000_000_u64;

        // Seed epoch 1 and nonce 1 via a valid frame.
        let att1 = HostAttestation::sign(&key, &source_world, 1, [3_u8; 32], true, now_ms, 60_000)
            .map_err(|err| TestCaseError::fail(format!("sign att1: {err}")))?;
        let frame1 = CrossWorldFrame::sign(&key, att1, &target_world, "alice", 1, payload.clone())
            .map_err(|err| TestCaseError::fail(format!("sign frame1: {err}")))?;
        prop_assert!(store
            .verify_cross_world_frame(&frame1, true, CarrierKind::Https, &route_policy, now_ms)
            .is_ok());
        prop_assert_eq!(store.highest_epoch(&host_key, &source_world), Some(1));
        prop_assert_eq!(store.last_nonce(&host_key, &source_world, &target_world), Some(1));

        // A higher-epoch attestation inside a rejected frame (replayed nonce, target write
        // forbidden, or carrier downgrade) MUST NOT mutate highest_epoch or last_nonce.
        let att_hi = HostAttestation::sign(
            &key,
            &source_world,
            1 + epoch_jump,
            [4_u8; 32],
            true,
            now_ms,
            60_000,
        )
        .map_err(|err| TestCaseError::fail(format!("sign att_hi: {err}")))?;

        let replay_frame = CrossWorldFrame::sign(
            &key,
            att_hi.clone(),
            &target_world,
            "alice",
            1,
            payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("sign replay_frame: {err}")))?;
        prop_assert!(matches!(
            store.verify_cross_world_frame(
                &replay_frame,
                true,
                CarrierKind::Https,
                &route_policy,
                now_ms,
            ),
            Err(CrossHostTrustError::ReplayNonce { nonce: 1, last_seen: 1 })
        ), "expected true");
        prop_assert_eq!(store.highest_epoch(&host_key, &source_world), Some(1));
        prop_assert_eq!(store.last_nonce(&host_key, &source_world, &target_world), Some(1));

        let next_frame = CrossWorldFrame::sign(&key, att_hi, &target_world, "alice", 2, payload)
            .map_err(|err| TestCaseError::fail(format!("sign next_frame: {err}")))?;

        // Target world write forbidden -> atomic rollback.
        prop_assert!(matches!(
            store.verify_cross_world_frame(
                &next_frame,
                false,
                CarrierKind::Https,
                &route_policy,
                now_ms,
            ),
            Err(CrossHostTrustError::CrossWorldWriteForbidden { .. })
        ), "expected false");
        prop_assert_eq!(store.highest_epoch(&host_key, &source_world), Some(1));
        prop_assert_eq!(store.last_nonce(&host_key, &source_world, &target_world), Some(1));

        // Carrier downgrade (Telnet < Https) -> atomic rollback.
        prop_assert!(matches!(
            store.verify_cross_world_frame(
                &next_frame,
                true,
                CarrierKind::Telnet,
                &route_policy,
                now_ms,
            ),
            Err(CrossHostTrustError::RoutePolicyViolation(_))
        ));
        prop_assert_eq!(store.highest_epoch(&host_key, &source_world), Some(1));
        prop_assert_eq!(store.last_nonce(&host_key, &source_world, &target_world), Some(1));

        // Same-world frame fails closed.
        let same_world_frame = CrossWorldFrame::sign(
            &key,
            next_frame.source_attestation.clone(),
            &source_world,
            "alice",
            2,
            Vec::new(),
        )
        .map_err(|err| TestCaseError::fail(format!("sign same_world: {err}")))?;
        prop_assert!(matches!(
            store.verify_cross_world_frame(
                &same_world_frame,
                true,
                CarrierKind::Https,
                &route_policy,
                now_ms,
            ),
            Err(CrossHostTrustError::SameWorldCrossFrame { .. })
        ), "expected true");
        prop_assert_eq!(store.highest_epoch(&host_key, &source_world), Some(1));
    }

    #[test]
    fn cross_world_frame_route_isolation_and_json_roundtrip(
        key_byte in 1_u8..=250_u8,
        source_world in arb_world_id(),
        target_a in arb_world_id(),
        target_b in arb_world_id(),
        step in 1_u64..10_u64,
        payload in prop::collection::vec(any::<u8>(), 0..24),
    ) {
        prop_assume!(source_world != target_a);
        prop_assume!(source_world != target_b);
        prop_assume!(target_a != target_b);

        let key = SigningKey::from_bytes(&[key_byte; 32]);
        let host_key = key.verifying_key().to_bytes();
        let mut store = pinned_store(&key)?;
        let route_policy = https_route_policy();
        let now_ms = 3_000_000_u64;

        let att = HostAttestation::sign(&key, &source_world, 1, [9_u8; 32], true, now_ms, 60_000)
            .map_err(|err| TestCaseError::fail(format!("sign att: {err}")))?;

        let frame_a = CrossWorldFrame::sign(&key, att.clone(), &target_a, "p1", step, payload.clone())
            .map_err(|err| TestCaseError::fail(format!("sign frame_a: {err}")))?;

        // JSON round-trip preserves exact equality and passes verification.
        let encoded = serde_json::to_string(&frame_a)
            .map_err(|err| TestCaseError::fail(format!("serialize frame_a: {err}")))?;
        let decoded: CrossWorldFrame = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize frame_a: {err}")))?;
        prop_assert_eq!(&decoded, &frame_a);

        prop_assert!(store
            .verify_cross_world_frame(&decoded, true, CarrierKind::IrohQuic, &route_policy, now_ms)
            .is_ok());
        prop_assert_eq!(store.last_nonce(&host_key, &source_world, &target_a), Some(step));
        prop_assert_eq!(store.last_nonce(&host_key, &source_world, &target_b), None);

        // Distinct target_b route starts its own nonce sequence cleanly at 1.
        let frame_b = CrossWorldFrame::sign(&key, att, &target_b, "p1", 1, payload)
            .map_err(|err| TestCaseError::fail(format!("sign frame_b: {err}")))?;
        prop_assert!(store
            .verify_cross_world_frame(&frame_b, true, CarrierKind::Https, &route_policy, now_ms)
            .is_ok());
        prop_assert_eq!(store.last_nonce(&host_key, &source_world, &target_b), Some(1));
    }
}
