#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests pairing `multi_node_session::trust` and
//! `multi_transport` (`pkgs/id/crates/id-worlds`).
//!
//! Verifies fail-closed cross-host attestation verification, carrier
//! non-downgrade across both `CrossHostTrustPolicy::min_carrier` and
//! `AsymmetricRoutePolicy::min_carrier`, atomic watermark/nonce updates,
//! store-and-forward receipt-time revocation, and `WorldJoinPolicy` carrier
//! tier enforcement.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::multi_node_session::{
    CrossHostTrustError, CrossHostTrustPolicy, CrossHostTrustStore, CrossWorldFrame,
    HostAttestation,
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

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,15}"
}

proptest! {
    /// A pinned host's signed `CrossWorldFrame` is accepted iff the carrier
    /// satisfies both `CrossHostTrustPolicy::min_carrier` and
    /// `AsymmetricRoutePolicy::authorize_write`; rejected frames leave
    /// `highest_epoch` and `last_nonce` untouched, while accepted frames enforce
    /// strictly monotonic nonces and reject replays.
    #[test]
    fn cross_world_frame_enforces_dual_carrier_floors_and_monotonic_nonce(
        secret in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        epoch in 1u64..1_000,
        issued_at_ms in 10_000u64..1_000_000,
        ttl_ms in 1_000u64..60_000,
        nonce1 in 1u64..10_000,
        nonce_step in 1u64..10_000,
        policy_min in arb_carrier(),
        route_min in arb_carrier(),
        carrier in arb_carrier(),
        payload in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let signing_key = SigningKey::from_bytes(&secret);
        let host_key = signing_key.verifying_key().to_bytes();
        let mut policy = CrossHostTrustPolicy {
            min_carrier: policy_min,
            ..CrossHostTrustPolicy::default()
        };
        policy
            .pin_host(host_key, "host-a")
            .map_err(|err| TestCaseError::fail(format!("pin_host failed: {err}")))?;
        let mut store = CrossHostTrustStore::new(policy);

        let att = HostAttestation::sign(
            &signing_key,
            "world-src",
            epoch,
            policy_digest,
            true,
            issued_at_ms,
            ttl_ms,
        )
        .map_err(|err| TestCaseError::fail(format!("attestation sign failed: {err}")))?;

        let frame1 = CrossWorldFrame::sign(
            &signing_key,
            att.clone(),
            "world-dst",
            "participant-1",
            nonce1,
            payload.clone(),
        )
        .map_err(|err| TestCaseError::fail(format!("frame1 sign failed: {err}")))?;

        let route_policy = AsymmetricRoutePolicy {
            min_carrier: route_min,
            read_carrier: CarrierKind::IrohQuic,
            write_carrier: CarrierKind::IrohQuic,
        };

        let carrier_ok = carrier.supports_writes()
            && carrier.security_tier() >= policy_min.security_tier()
            && carrier.security_tier() >= route_min.security_tier();

        let res1 = store.verify_cross_world_frame(&frame1, true, carrier, &route_policy, issued_at_ms);
        if !carrier_ok {
            prop_assert!(matches!(res1, Err(CrossHostTrustError::RoutePolicyViolation(_))));
            prop_assert_eq!(store.highest_epoch(&host_key, "world-src"), None);
            prop_assert_eq!(store.last_nonce(&host_key, "world-src", "world-dst"), None);
        } else {
            prop_assert!(res1.is_ok());
            prop_assert_eq!(store.highest_epoch(&host_key, "world-src"), Some(epoch));
            prop_assert_eq!(store.last_nonce(&host_key, "world-src", "world-dst"), Some(nonce1));

            // Replaying the same nonce must fail closed with ReplayNonce.
            let replay = store.verify_cross_world_frame(&frame1, true, carrier, &route_policy, issued_at_ms);
            prop_assert_eq!(
                replay,
                Err(CrossHostTrustError::ReplayNonce {
                    nonce: nonce1,
                    last_seen: nonce1,
                })
            );

            // Strictly larger nonce succeeds and advances watermark.
            let nonce2 = nonce1 + nonce_step;
            let frame2 = CrossWorldFrame::sign(
                &signing_key,
                att,
                "world-dst",
                "participant-1",
                nonce2,
                payload,
            )
            .map_err(|err| TestCaseError::fail(format!("frame2 sign failed: {err}")))?;
            prop_assert!(
                store
                    .verify_cross_world_frame(&frame2, true, carrier, &route_policy, issued_at_ms)
                    .is_ok()
            );
            prop_assert_eq!(store.last_nonce(&host_key, "world-src", "world-dst"), Some(nonce2));
        }
    }

    /// Epoch regression and attestation expiry always fail closed without
    /// regressing the recorded `highest_epoch` watermark.
    #[test]
    fn attestation_epoch_regression_and_ttl_expiry_fail_closed(
        secret in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        world_id in arb_world_id(),
        epoch_low in 0u64..500,
        epoch_delta in 1u64..500,
        issued_at_ms in 100_000u64..1_000_000,
        ttl_ms in 1_000u64..60_000,
        extra_past_ms in 0u64..10_000,
    ) {
        let signing_key = SigningKey::from_bytes(&secret);
        let host_key = signing_key.verifying_key().to_bytes();
        let mut policy = CrossHostTrustPolicy::default();
        policy
            .pin_host(host_key, "pinned")
            .map_err(|err| TestCaseError::fail(format!("pin_host failed: {err}")))?;
        let mut store = CrossHostTrustStore::new(policy);

        let epoch_high = epoch_low + epoch_delta;
        let att_high = HostAttestation::sign(
            &signing_key,
            world_id.clone(),
            epoch_high,
            policy_digest,
            true,
            issued_at_ms,
            ttl_ms,
        )
        .map_err(|err| TestCaseError::fail(format!("att_high sign failed: {err}")))?;
        prop_assert!(store.verify_attestation(&att_high, issued_at_ms).is_ok());
        prop_assert_eq!(store.highest_epoch(&host_key, &world_id), Some(epoch_high));

        // Lower epoch must fail with EpochRegression and preserve epoch_high.
        let att_low = HostAttestation::sign(
            &signing_key,
            world_id.clone(),
            epoch_low,
            policy_digest,
            true,
            issued_at_ms,
            ttl_ms,
        )
        .map_err(|err| TestCaseError::fail(format!("att_low sign failed: {err}")))?;
        let reg = store.verify_attestation(&att_low, issued_at_ms);
        prop_assert!(matches!(
            reg,
            Err(CrossHostTrustError::EpochRegression {
                observed,
                min_expected,
                ..
            }) if observed == epoch_low && min_expected == epoch_high
        ), "assertion failed");
        prop_assert_eq!(store.highest_epoch(&host_key, &world_id), Some(epoch_high));

        // Evaluating at or after expires_at_ms must fail with Expired.
        let now_expired = att_high.expires_at_ms().saturating_add(extra_past_ms);
        let exp = store.verify_attestation(&att_high, now_expired);
        prop_assert_eq!(
            exp,
            Err(CrossHostTrustError::Expired {
                now_ms: now_expired,
                expires_at_ms: att_high.expires_at_ms(),
            })
        );
    }

    /// Disallowing cross-world writes on either the source attestation or the
    /// target world always fails closed with `CrossWorldWriteForbidden` even on
    /// `CarrierKind::IrohQuic`, leaving nonces unadvanced.
    #[test]
    fn cross_world_write_policy_blocks_frame_even_on_highest_carrier(
        secret in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        source_allowed in any::<bool>(),
        target_allowed in any::<bool>(),
        nonce in 1u64..10_000,
    ) {
        prop_assume!(!(source_allowed && target_allowed));

        let signing_key = SigningKey::from_bytes(&secret);
        let host_key = signing_key.verifying_key().to_bytes();
        let mut policy = CrossHostTrustPolicy {
            min_carrier: CarrierKind::Https,
            ..CrossHostTrustPolicy::default()
        };
        policy
            .pin_host(host_key, "host-a")
            .map_err(|err| TestCaseError::fail(format!("pin_host failed: {err}")))?;
        let mut store = CrossHostTrustStore::new(policy);

        let att = HostAttestation::sign(
            &signing_key,
            "world-alpha",
            1,
            policy_digest,
            source_allowed,
            50_000,
            10_000,
        )
        .map_err(|err| TestCaseError::fail(format!("att sign failed: {err}")))?;
        let frame = CrossWorldFrame::sign(
            &signing_key,
            att,
            "world-beta",
            "part-1",
            nonce,
            b"move".to_vec(),
        )
        .map_err(|err| TestCaseError::fail(format!("frame sign failed: {err}")))?;
        let route_policy = AsymmetricRoutePolicy {
            min_carrier: CarrierKind::Https,
            read_carrier: CarrierKind::IrohQuic,
            write_carrier: CarrierKind::IrohQuic,
        };

        let res = store.verify_cross_world_frame(
            &frame,
            target_allowed,
            CarrierKind::IrohQuic,
            &route_policy,
            50_000,
        );
        let expected_world = if !source_allowed {
            "world-alpha"
        } else {
            "world-beta"
        };
        prop_assert_eq!(
            res,
            Err(CrossHostTrustError::CrossWorldWriteForbidden {
                world_id: expected_world.to_owned(),
            })
        );
        prop_assert_eq!(store.last_nonce(&host_key, "world-alpha", "world-beta"), None);
    }

    /// `verify_store_and_forward_receipt` prioritizes receipt-time capability
    /// revocation over carrier checks, rejects write envelopes on read-only
    /// carriers (`Gopher`), and rejects carrier downgrades below `min_carrier`.
    #[test]
    fn store_and_forward_receipt_enforces_revocation_write_and_tier_order(
        cap_id in "[a-z0-9]{4,16}",
        is_revoked in any::<bool>(),
        is_write in any::<bool>(),
        min_carrier in arb_carrier(),
        carrier in arb_carrier(),
    ) {
        let mut revoked = BTreeSet::new();
        if is_revoked {
            revoked.insert(cap_id.clone());
        }
        let policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier: CarrierKind::IrohQuic,
            write_carrier: CarrierKind::IrohQuic,
        };
        let env = StoreAndForwardEnvelope {
            envelope_id: "env-1".to_owned(),
            capability_id: cap_id.clone(),
            carrier,
            is_write,
            payload: "cmd".to_owned(),
        };

        let res = verify_store_and_forward_receipt(&env, &policy, &revoked);
        if is_revoked {
            prop_assert_eq!(res, Err(TransportError::CapabilityRevoked(cap_id)));
        } else if is_write && !carrier.supports_writes() {
            prop_assert_eq!(res, Err(TransportError::ReadOnlyCarrier(carrier)));
        } else if carrier.security_tier() < min_carrier.security_tier() {
            prop_assert_eq!(
                res,
                Err(TransportError::CarrierDowngrade {
                    required: min_carrier,
                    required_tier: min_carrier.security_tier(),
                    proposed: carrier,
                    proposed_tier: carrier.security_tier(),
                })
            );
        } else {
            prop_assert_eq!(res, Ok(()));
        }
    }

    /// `WorldJoinPolicy::authorize_join` grants `JoinAccess::Full` iff the
    /// arriving carrier meets `min_join_carrier.security_tier()`, `ReadOnly`
    /// when below the floor with `allow_read_only_below_min == true`, and
    /// `TransportError::CarrierDowngrade` otherwise.
    #[test]
    fn world_join_policy_partition_over_all_carriers(
        min_join_carrier in arb_carrier(),
        carrier in arb_carrier(),
        allow_read_only_below_min in any::<bool>(),
    ) {
        let join_policy = WorldJoinPolicy {
            min_join_carrier,
            allow_read_only_below_min,
        };
        let res = join_policy.authorize_join(carrier);
        if carrier.security_tier() >= min_join_carrier.security_tier() {
            prop_assert_eq!(res, Ok(JoinAccess::Full));
        } else if allow_read_only_below_min {
            prop_assert_eq!(res, Ok(JoinAccess::ReadOnly));
        } else {
            prop_assert_eq!(
                res,
                Err(TransportError::CarrierDowngrade {
                    required: min_join_carrier,
                    required_tier: min_join_carrier.security_tier(),
                    proposed: carrier,
                    proposed_tier: carrier.security_tier(),
                })
            );
        }
    }
}
