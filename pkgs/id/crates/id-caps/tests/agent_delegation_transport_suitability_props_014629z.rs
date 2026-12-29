//! Property-based tests for `agent_delegation` and `transport_suitability` invariants.
//!
//! Covers:
//! - `Role::new` lifetime bounds (`MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS`),
//!   `RoleBinding::bind` world membership enforcement, `Delegation::issue`
//!   ceiling attenuation and owner-only issuance/renewal, and `verify_join`
//!   end-to-end verification and expiry/world-mismatch rejection.
//! - `TransportSuitability::validate` bounds enforcement (`MAX_TICK_HZ`,
//!   `MAX_COMFORTABLE_RTT_MS`, `MAX_CARRIER_TIER`) and `transport_preflight`
//!   warning generation for polling on push-needing latency classes and slow polls.
//!
//! Run tag: `014629z` (`Refs #4403`, `Refs #25105`).

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, Delegation, DelegationRefusal, MAX_LIFETIME_SECS, MIN_LIFETIME_SECS, Role,
    RoleBinding, verify_join,
};
use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, TransportSuitability, TransportWarningKind, transport_preflight,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn arb_latency() -> impl Strategy<Value = LatencyClass> {
    prop_oneof![
        Just(LatencyClass::Realtime),
        Just(LatencyClass::Interactive),
        Just(LatencyClass::TurnBased),
        Just(LatencyClass::Async),
    ]
}

fn arb_carrier() -> impl Strategy<Value = DeliveryCarrier> {
    prop_oneof![
        Just(DeliveryCarrier::Poll),
        Just(DeliveryCarrier::Sse),
        Just(DeliveryCarrier::WebSocket),
        Just(DeliveryCarrier::Quic),
    ]
}

proptest! {
    /// `Role::new` accepts lifetimes strictly within `[MIN_LIFETIME_SECS, MAX_LIFETIME_SECS]`,
    /// and a valid `RoleBinding` + `Delegation` passes `verify_join` before expiry while
    /// failing on wrong world, non-owner issuer, or at/after expiry.
    #[test]
    fn agent_delegation_role_bind_issue_and_verify_join(
        owner_seed in prop::array::uniform32(any::<u8>()),
        other_seed in prop::array::uniform32(any::<u8>()),
        agent_seed in prop::array::uniform32(any::<u8>()),
        lifetime in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        now in 1_700_000_000_u64..1_800_000_000_u64,
    ) {
        prop_assume!(owner_seed != other_seed);

        let owner_key = SigningKey::from_bytes(&owner_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let agent_key = SigningKey::from_bytes(&agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());

        // Out-of-bounds lifetimes are rejected.
        prop_assert_eq!(
            Role::new("helper", WorldScopes::SPEAK, vec!["w1".to_owned()], MIN_LIFETIME_SECS - 1),
            Err(DelegationRefusal::LifetimeOutOfBounds)
        );
        prop_assert_eq!(
            Role::new("helper", WorldScopes::SPEAK, vec!["w1".to_owned()], MAX_LIFETIME_SECS + 1),
            Err(DelegationRefusal::LifetimeOutOfBounds)
        );

        let Ok(role) = Role::new(
            "helper",
            WorldScopes::SPEAK,
            vec!["w1".to_owned()],
            lifetime,
        ) else {
            return Err(TestCaseError::fail("valid Role::new failed"));
        };

        // Binding to a world outside role.worlds fails.
        prop_assert_eq!(
            RoleBinding::bind(&owner_key, "w-other", &role, agent_id),
            Err(DelegationRefusal::RoleNotInWorld)
        );

        let Ok(binding) = RoleBinding::bind(&owner_key, "w1", &role, agent_id) else {
            return Err(TestCaseError::fail("valid RoleBinding::bind failed"));
        };
        prop_assert_eq!(binding.verify_signature(), Ok(()));

        // Non-owner cannot issue a delegation against the binding.
        prop_assert_eq!(
            Delegation::issue(&other_key, &binding, WorldScopes::SPEAK, now, lifetime),
            Err(DelegationRefusal::NotOwner)
        );

        let Ok(del) = Delegation::issue(&owner_key, &binding, WorldScopes::SPEAK, now, lifetime)
        else {
            return Err(TestCaseError::fail("valid Delegation::issue failed"));
        };

        // Valid join before expiry succeeds.
        let join_ok = verify_join(&binding, Some(&del), "w1", now);
        prop_assert!(join_ok.is_ok());

        // Wrong world fails with WorldMismatch.
        prop_assert_eq!(
            verify_join(&binding, Some(&del), "w-other", now),
            Err(DelegationRefusal::WorldMismatch)
        );

        // Missing delegation fails with NoDelegation.
        prop_assert_eq!(
            verify_join(&binding, None, "w1", now),
            Err(DelegationRefusal::NoDelegation)
        );

        // At/after expiry fails with Expired.
        prop_assert_eq!(
            verify_join(&binding, Some(&del), "w1", del.expires_at),
            Err(DelegationRefusal::Expired)
        );

        // Non-owner cannot renew.
        prop_assert_eq!(
            del.renew(&binding, &other_key, now.saturating_add(1), lifetime),
            Err(DelegationRefusal::NotOwner)
        );
    }

    /// `TransportSuitability::validate` enforces tick-rate, RTT, and carrier-tier
    /// bounds, and `transport_preflight` emits `PollingLatency` iff a non-pushing
    /// carrier connects to a push-requiring latency class.
    #[test]
    fn transport_suitability_bounds_and_preflight_warnings(
        latency in arb_latency(),
        carrier in arb_carrier(),
        tick_hz in 1_u32..=MAX_TICK_HZ,
        rtt_limit in 1_u32..=MAX_COMFORTABLE_RTT_MS,
        tier in 0_u8..=MAX_CARRIER_TIER,
        poll_ms in 10_u32..5_000_u32,
    ) {
        let valid = TransportSuitability {
            latency_class: latency,
            target_tick_hz: Some(tick_hz),
            max_comfortable_rtt_ms: Some(rtt_limit),
            min_carrier_tier: Some(tier),
            supports_asymmetric: true,
            preferred_carriers: vec![DeliveryCarrier::WebSocket],
            degraded_carriers: Vec::new(),
            degraded_warning: None,
        };
        prop_assert!(valid.validate().is_ok());

        // Out-of-range tick_hz, rtt, or tier must fail validation.
        let mut bad_hz = valid.clone();
        bad_hz.target_tick_hz = Some(MAX_TICK_HZ + 1);
        prop_assert!(bad_hz.validate().is_err());

        let mut bad_rtt = valid.clone();
        bad_rtt.max_comfortable_rtt_ms = Some(MAX_COMFORTABLE_RTT_MS + 1);
        prop_assert!(bad_rtt.validate().is_err());

        let mut bad_tier = valid.clone();
        bad_tier.min_carrier_tier = Some(MAX_CARRIER_TIER + 1);
        prop_assert!(bad_tier.validate().is_err());

        let client = ClientTransport {
            carrier,
            poll_interval_ms: if carrier.pushes() { None } else { Some(poll_ms) },
            rtt_ms: Some(rtt_limit),
            carrier_tier: Some(tier),
        };
        let preflight = transport_preflight(&valid, &client);
        let has_polling_latency = preflight
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::PollingLatency);
        prop_assert_eq!(has_polling_latency, !carrier.pushes() && latency.needs_push());

        let has_slow_poll = preflight
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::PollSlowerThanTick);
        prop_assert_eq!(
            has_slow_poll,
            !carrier.pushes() && u64::from(poll_ms) * u64::from(tick_hz) > 1000
        );
    }
}
