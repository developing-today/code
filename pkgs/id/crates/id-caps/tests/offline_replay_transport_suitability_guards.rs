//! Defensive offline-replay verification guards for `id_caps::transport_suitability`.
//!
//! Covers fail-closed validation of declaration bounds (`MAX_CARRIER_TIER`,
//! `MAX_TICK_HZ`, `MAX_COMFORTABLE_RTT_MS`, `MAX_WARNING_CHARS`), blocking
//! enforcement on `BelowMinTier` downgrades, and non-blocking advisory warnings
//! on polling/RTT degradation.

use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, MAX_WARNING_CHARS, TransportSuitability, TransportWarningKind,
    transport_preflight,
};

fn baseline_realtime_decl() -> TransportSuitability {
    TransportSuitability {
        latency_class: LatencyClass::Realtime,
        target_tick_hz: Some(20),
        max_comfortable_rtt_ms: Some(150),
        min_carrier_tier: Some(2),
        supports_asymmetric: false,
        preferred_carriers: vec![DeliveryCarrier::Quic, DeliveryCarrier::WebSocket],
        degraded_carriers: vec![DeliveryCarrier::Poll],
        degraded_warning: Some("Use WebSocket or QUIC for realtime updates.".to_owned()),
    }
}

#[test]
fn declaration_validation_rejects_out_of_bounds_parameters() {
    let valid = baseline_realtime_decl();
    assert!(valid.validate().is_ok());

    let mut bad_tier = baseline_realtime_decl();
    bad_tier.min_carrier_tier = Some(MAX_CARRIER_TIER + 1);
    assert!(bad_tier.validate().is_err());

    let mut bad_tick = baseline_realtime_decl();
    bad_tick.target_tick_hz = Some(MAX_TICK_HZ + 1);
    assert!(bad_tick.validate().is_err());

    let mut bad_rtt = baseline_realtime_decl();
    bad_rtt.max_comfortable_rtt_ms = Some(MAX_COMFORTABLE_RTT_MS + 1);
    assert!(bad_rtt.validate().is_err());

    let mut long_warning = baseline_realtime_decl();
    long_warning.degraded_warning = Some("w".repeat(MAX_WARNING_CHARS + 1));
    assert!(long_warning.validate().is_err());
}

#[test]
fn below_min_carrier_tier_is_blocking_while_compliant_quic_is_clean() {
    let decl = baseline_realtime_decl();

    let compliant_client = ClientTransport {
        carrier: DeliveryCarrier::Quic,
        poll_interval_ms: None,
        rtt_ms: Some(40),
        carrier_tier: Some(2),
    };
    let clean = transport_preflight(&decl, &compliant_client);
    assert!(!clean.blocks());
    assert!(clean.warnings.is_empty());

    let downgraded_tier_client = ClientTransport {
        carrier: DeliveryCarrier::Quic,
        poll_interval_ms: None,
        rtt_ms: Some(40),
        carrier_tier: Some(1),
    };
    let blocked = transport_preflight(&decl, &downgraded_tier_client);
    assert!(blocked.blocks());
    assert!(
        blocked
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::BelowMinTier && w.blocking)
    );
}

#[test]
fn polling_and_high_rtt_emit_advisory_non_blocking_warnings_with_upgrade_hints() {
    let decl = baseline_realtime_decl();
    let slow_poll_client = ClientTransport {
        carrier: DeliveryCarrier::Poll,
        poll_interval_ms: Some(500),
        rtt_ms: Some(300),
        carrier_tier: Some(2),
    };

    let report = transport_preflight(&decl, &slow_poll_client);
    assert!(!report.blocks());
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::PollingLatency && !w.blocking)
    );
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::PollSlowerThanTick && !w.blocking)
    );
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::RttAboveComfort && !w.blocking)
    );
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::DegradedCarrier && !w.blocking)
    );
    assert!(!report.upgrade_hints.is_empty());
}
