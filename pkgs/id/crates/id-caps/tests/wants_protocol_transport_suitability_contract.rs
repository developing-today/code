//! Contract tests pinning `id_caps::transport_suitability` (#21549) against
//! `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`, where `transport_suitability`
//! currently has zero specification mentions.

use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, MAX_WARNING_CHARS, TransportPreflight, TransportSuitability, TransportWarningKind,
    transport_preflight,
};

fn realtime_declaration() -> TransportSuitability {
    TransportSuitability {
        latency_class: LatencyClass::Realtime,
        target_tick_hz: Some(20),
        max_comfortable_rtt_ms: Some(150),
        min_carrier_tier: Some(2),
        supports_asymmetric: false,
        preferred_carriers: vec![DeliveryCarrier::Quic, DeliveryCarrier::WebSocket],
        degraded_carriers: vec![DeliveryCarrier::Poll],
        degraded_warning: Some(String::from("Polling makes movement stutter.")),
    }
}

const fn base_client(carrier: DeliveryCarrier) -> ClientTransport {
    ClientTransport {
        carrier,
        poll_interval_ms: None,
        rtt_ms: None,
        carrier_tier: None,
    }
}

fn warning_kinds(report: &TransportPreflight) -> Vec<TransportWarningKind> {
    report.warnings.iter().map(|warning| warning.kind).collect()
}

#[test]
fn constants_latency_classes_and_delivery_carrier_properties() {
    assert_eq!(MAX_CARRIER_TIER, 3);
    assert_eq!(MAX_TICK_HZ, 1000);
    assert_eq!(MAX_COMFORTABLE_RTT_MS, 60_000);
    assert_eq!(MAX_WARNING_CHARS, 280);

    assert!(LatencyClass::Realtime.needs_push());
    assert!(LatencyClass::Interactive.needs_push());
    assert!(!LatencyClass::TurnBased.needs_push());
    assert!(!LatencyClass::Async.needs_push());

    assert_eq!(
        DeliveryCarrier::BEST_FIRST,
        [
            DeliveryCarrier::Quic,
            DeliveryCarrier::WebSocket,
            DeliveryCarrier::Sse,
            DeliveryCarrier::Poll,
        ]
    );
    assert!(DeliveryCarrier::Poll < DeliveryCarrier::Sse);
    assert!(DeliveryCarrier::Sse < DeliveryCarrier::WebSocket);
    assert!(DeliveryCarrier::WebSocket < DeliveryCarrier::Quic);

    assert_eq!(DeliveryCarrier::Poll.as_str(), "poll");
    assert_eq!(DeliveryCarrier::Sse.as_str(), "sse");
    assert_eq!(DeliveryCarrier::WebSocket.as_str(), "ws");
    assert_eq!(DeliveryCarrier::Quic.as_str(), "quic");
    assert_eq!(format!("{}", DeliveryCarrier::WebSocket), "ws");

    assert!(!DeliveryCarrier::Poll.pushes());
    assert!(DeliveryCarrier::Sse.pushes());
    assert!(DeliveryCarrier::WebSocket.pushes());
    assert!(DeliveryCarrier::Quic.pushes());

    assert!(!DeliveryCarrier::Poll.bidirectional());
    assert!(!DeliveryCarrier::Sse.bidirectional());
    assert!(DeliveryCarrier::WebSocket.bidirectional());
    assert!(DeliveryCarrier::Quic.bidirectional());
}

#[test]
fn validate_enforces_ranges_disjoint_lists_and_single_line_warnings() {
    let valid = realtime_declaration();
    assert_eq!(valid.validate(), Ok(()));

    let mut bad_tick_zero = realtime_declaration();
    bad_tick_zero.target_tick_hz = Some(0);
    assert!(bad_tick_zero.validate().is_err());

    let mut bad_tick_high = realtime_declaration();
    bad_tick_high.target_tick_hz = Some(MAX_TICK_HZ + 1);
    assert!(bad_tick_high.validate().is_err());

    let mut async_with_tick = realtime_declaration();
    async_with_tick.latency_class = LatencyClass::Async;
    async_with_tick.target_tick_hz = Some(1);
    assert!(async_with_tick.validate().is_err());

    let mut bad_rtt_zero = realtime_declaration();
    bad_rtt_zero.max_comfortable_rtt_ms = Some(0);
    assert!(bad_rtt_zero.validate().is_err());

    let mut bad_rtt_high = realtime_declaration();
    bad_rtt_high.max_comfortable_rtt_ms = Some(MAX_COMFORTABLE_RTT_MS + 1);
    assert!(bad_rtt_high.validate().is_err());

    let mut bad_tier = realtime_declaration();
    bad_tier.min_carrier_tier = Some(MAX_CARRIER_TIER + 1);
    assert!(bad_tier.validate().is_err());

    let mut duplicate_preferred = realtime_declaration();
    duplicate_preferred.preferred_carriers =
        vec![DeliveryCarrier::Quic, DeliveryCarrier::Quic];
    assert!(duplicate_preferred.validate().is_err());

    let mut overlap = realtime_declaration();
    overlap.degraded_carriers = vec![DeliveryCarrier::WebSocket];
    if let Err(err) = overlap.validate() {
        let rendered = format!("{err}");
        assert!(rendered.starts_with("[platforms.transport]: "));
        assert!(rendered.contains("both preferred and degraded"));
    } else {
        assert_eq!(overlap.validate().is_err(), true);
    }

    let mut blank_warning = realtime_declaration();
    blank_warning.degraded_warning = Some(String::from("   "));
    assert!(blank_warning.validate().is_err());

    let mut long_warning = realtime_declaration();
    long_warning.degraded_warning = Some("w".repeat(MAX_WARNING_CHARS + 1));
    assert!(long_warning.validate().is_err());

    let mut multiline_warning = realtime_declaration();
    multiline_warning.degraded_warning = Some(String::from("line1\nline2"));
    assert!(multiline_warning.validate().is_err());
}

#[test]
fn preflight_reports_advisory_warnings_and_upgrade_hints_in_order() {
    let declared = realtime_declaration();

    let poll_report = transport_preflight(
        &declared,
        &ClientTransport {
            carrier: DeliveryCarrier::Poll,
            poll_interval_ms: Some(1000),
            rtt_ms: Some(80),
            carrier_tier: Some(2),
        },
    );
    assert_eq!(
        warning_kinds(&poll_report),
        vec![
            TransportWarningKind::PollingLatency,
            TransportWarningKind::PollSlowerThanTick,
            TransportWarningKind::DegradedCarrier,
        ]
    );
    assert_eq!(
        poll_report.warnings[2].message,
        "Polling makes movement stutter."
    );
    assert!(!poll_report.blocks());
    assert_eq!(
        poll_report.upgrade_hints,
        vec![DeliveryCarrier::Quic, DeliveryCarrier::WebSocket]
    );

    // High RTT on WebSocket hints only strictly better carrier (QUIC).
    let high_rtt = transport_preflight(
        &declared,
        &ClientTransport {
            rtt_ms: Some(300),
            ..base_client(DeliveryCarrier::WebSocket)
        },
    );
    assert_eq!(
        warning_kinds(&high_rtt),
        vec![TransportWarningKind::RttAboveComfort]
    );
    assert!(!high_rtt.blocks());
    assert_eq!(high_rtt.upgrade_hints, vec![DeliveryCarrier::Quic]);

    // Suitable QUIC carrier at tier 3 gets no warnings or hints.
    let ok_report = transport_preflight(
        &declared,
        &ClientTransport {
            carrier: DeliveryCarrier::Quic,
            poll_interval_ms: None,
            rtt_ms: Some(40),
            carrier_tier: Some(3),
        },
    );
    assert_eq!(ok_report, TransportPreflight::default());
    assert!(!ok_report.blocks());
}

#[test]
fn preflight_asymmetric_sse_and_blocking_tier_rules() {
    let mut declared = realtime_declaration();

    let sse_report = transport_preflight(&declared, &base_client(DeliveryCarrier::Sse));
    assert_eq!(
        warning_kinds(&sse_report),
        vec![TransportWarningKind::AsymmetricCarrier]
    );
    assert!(!sse_report.blocks());
    assert_eq!(
        sse_report.upgrade_hints,
        vec![DeliveryCarrier::Quic, DeliveryCarrier::WebSocket]
    );

    declared.supports_asymmetric = true;
    assert_eq!(
        transport_preflight(&declared, &base_client(DeliveryCarrier::Sse)),
        TransportPreflight::default()
    );

    // Below minimum carrier tier is the sole blocking finding and emits no hints alone.
    let blocked = transport_preflight(
        &declared,
        &ClientTransport {
            carrier_tier: Some(1),
            ..base_client(DeliveryCarrier::Quic)
        },
    );
    assert_eq!(
        warning_kinds(&blocked),
        vec![TransportWarningKind::BelowMinTier]
    );
    assert!(blocked.blocks());
    assert!(blocked.warnings[0].blocking);
    assert!(blocked.upgrade_hints.is_empty());
}

#[test]
fn json_wire_format_and_deny_unknown_fields_hold() -> Result<(), serde_json::Error> {
    let declared = realtime_declaration();
    let encoded = serde_json::to_value(&declared)?;
    assert_eq!(encoded["latency_class"], "realtime");
    assert_eq!(
        encoded["preferred_carriers"],
        serde_json::json!(["quic", "ws"])
    );
    assert_eq!(encoded["degraded_carriers"], serde_json::json!(["poll"]));
    let decoded: TransportSuitability = serde_json::from_value(encoded)?;
    assert_eq!(decoded, declared);

    let minimal = TransportSuitability {
        latency_class: LatencyClass::TurnBased,
        target_tick_hz: None,
        max_comfortable_rtt_ms: None,
        min_carrier_tier: None,
        supports_asymmetric: false,
        preferred_carriers: Vec::new(),
        degraded_carriers: Vec::new(),
        degraded_warning: None,
    };
    assert_eq!(
        serde_json::to_value(&minimal)?,
        serde_json::json!({
            "latency_class": "turn-based",
            "supports_asymmetric": false
        })
    );

    // deny_unknown_fields rejects unexpected keys.
    let unknown: Result<TransportSuitability, _> = serde_json::from_value(serde_json::json!({
        "latency_class": "async",
        "extra_field": 1
    }));
    assert!(unknown.is_err());

    // TransportWarningKind serializes in snake_case.
    assert_eq!(
        serde_json::to_value(TransportWarningKind::PollSlowerThanTick)?,
        serde_json::json!("poll_slower_than_tick")
    );
    assert_eq!(
        serde_json::to_value(TransportWarningKind::BelowMinTier)?,
        serde_json::json!("below_min_tier")
    );
    Ok(())
}
