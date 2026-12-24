#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based tests for the `specialization × transport_suitability
//! × platform_performance_fixture` seam (`Refs #4403`, `Refs #25105`).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::platform_performance_fixture::{
    ECS_WORKLOAD_FIXTURE_ID, ECS_WORKLOAD_FIXTURE_VERSION, EcsWorkloadFixture,
    PerformanceFixtureError,
};
use id_caps::session_synth::{BuiltinSurface, default_surface_identity};
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, PlatformParitySnapshot,
    SPECIALIZATION_SCHEMA_VERSION, SpecializationEntry, SpecializationKind, SpecializationManifest,
    evaluate_specializations,
};
use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, TransportSuitability, TransportWarningKind, transport_preflight,
};
use proptest::prelude::*;

fn arb_surface() -> impl Strategy<Value = BuiltinSurface> {
    prop::sample::select(BuiltinSurface::ALL.to_vec())
}

fn arb_carrier() -> impl Strategy<Value = DeliveryCarrier> {
    prop::sample::select(DeliveryCarrier::BEST_FIRST.to_vec())
}

fn arb_latency_class() -> impl Strategy<Value = LatencyClass> {
    prop_oneof![
        Just(LatencyClass::Realtime),
        Just(LatencyClass::Interactive),
        Just(LatencyClass::TurnBased),
        Just(LatencyClass::Async),
    ]
}

fn arb_severity() -> impl Strategy<Value = DivergenceSeverity> {
    prop_oneof![
        Just(DivergenceSeverity::CosmeticOnly),
        Just(DivergenceSeverity::ErgonomicEnhanced),
        Just(DivergenceSeverity::FeatureExtended),
        Just(DivergenceSeverity::RulesDivergent),
    ]
}

fn arb_kind() -> impl Strategy<Value = SpecializationKind> {
    prop_oneof![
        Just(SpecializationKind::RawHtml),
        Just(SpecializationKind::RawCss),
        Just(SpecializationKind::RawHttpHeaders),
        Just(SpecializationKind::HttpCookies),
        Just(SpecializationKind::HttpSseStream),
        Just(SpecializationKind::KittyGraphics),
        Just(SpecializationKind::KittyKeyboard),
        Just(SpecializationKind::TerminalKeybindings),
        Just(SpecializationKind::GeminiClientCert),
        Just(SpecializationKind::LocalFsAccess),
        Just(SpecializationKind::NativeEngineHook),
    ]
}

fn make_entry(
    id: &str,
    platform: &str,
    kind: SpecializationKind,
    divergence: DivergenceSeverity,
    affects_other_platforms: bool,
    requires_capabilities: Vec<String>,
) -> SpecializationEntry {
    SpecializationEntry {
        id: id.to_owned(),
        platform: platform.to_owned(),
        kind,
        divergence,
        summary: format!("summary for {id}"),
        affects_other_platforms,
        other_platform_behavior: "standard portable fallback".to_owned(),
        requires_capabilities,
        params: BTreeMap::new(),
    }
}

proptest! {
    #[test]
    fn specialization_manifest_digest_and_snapshot_are_order_invariant(
        surface in arb_surface(),
        kind_a in arb_kind(),
        kind_b in arb_kind(),
        sev_a in arb_severity(),
        sev_b in arb_severity(),
        affects_a in any::<bool>(),
        affects_b in any::<bool>(),
        epoch in 1_u64..10_000,
        issued_at in 1_u64..100_000,
    ) {
        let decl = surface.declaration(default_surface_identity(surface), epoch, issued_at);
        let entry_a = make_entry("spec-alpha", &decl.platform, kind_a, sev_a, affects_a, Vec::new());
        let entry_b = make_entry("spec-beta", "other-platform", kind_b, sev_b, affects_b, Vec::new());

        let m_ab = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![entry_a.clone(), entry_b.clone()],
        };
        let m_ba = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![entry_b, entry_a],
        };

        prop_assert_eq!(m_ab.canonical_bytes(), m_ba.canonical_bytes());
        prop_assert_eq!(m_ab.digest(), m_ba.digest());
        prop_assert_eq!(m_ab.digest_hex().len(), 64);

        let snap_ab = PlatformParitySnapshot::capture(&m_ab, &decl);
        let snap_ba = PlatformParitySnapshot::capture(&m_ba, &decl);
        prop_assert_eq!(&snap_ab, &snap_ba);
        prop_assert_eq!(snap_ab.declaration_epoch, epoch);
        prop_assert_eq!(snap_ab.manifest_digest, m_ab.digest());

        let offered: BTreeSet<String> = decl.offered_capabilities.iter().cloned().collect();
        let pf = evaluate_specializations(&m_ab, &decl.platform, &offered);
        prop_assert_eq!(pf, snap_ab.preflight);
        prop_assert_eq!(
            sev_a.requires_blocking_interstitial(),
            sev_a == DivergenceSeverity::RulesDivergent
        );
    }

    #[test]
    fn transport_suitability_validation_and_preflight_blocking_invariants(
        latency_class in arb_latency_class(),
        carrier in arb_carrier(),
        min_tier in 0_u8..=MAX_CARRIER_TIER,
        client_tier in 0_u8..=MAX_CARRIER_TIER,
        rtt_ms in 1_u32..=MAX_COMFORTABLE_RTT_MS,
        comfort_rtt_ms in 1_u32..=MAX_COMFORTABLE_RTT_MS,
        tick_hz in 1_u32..=MAX_TICK_HZ,
        poll_ms in 1_u32..=5_000,
        supports_asymmetric in any::<bool>(),
    ) {
        let target_tick_hz = if latency_class == LatencyClass::Async {
            None
        } else {
            Some(tick_hz)
        };
        let declared = TransportSuitability {
            latency_class,
            target_tick_hz,
            max_comfortable_rtt_ms: Some(comfort_rtt_ms),
            min_carrier_tier: Some(min_tier),
            supports_asymmetric,
            preferred_carriers: vec![DeliveryCarrier::Quic],
            degraded_carriers: vec![DeliveryCarrier::Poll],
            degraded_warning: Some("Polling degrades live updates.".to_owned()),
        };
        prop_assert!(declared.validate().is_ok());

        let client = ClientTransport {
            carrier,
            poll_interval_ms: Some(poll_ms),
            rtt_ms: Some(rtt_ms),
            carrier_tier: Some(client_tier),
        };
        let pf = transport_preflight(&declared, &client);

        // Blocking occurs iff client carrier tier is below min_carrier_tier.
        prop_assert_eq!(pf.blocks(), client_tier < min_tier);
        let has_below_min = pf
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::BelowMinTier && w.blocking);
        prop_assert_eq!(has_below_min, client_tier < min_tier);

        // Warnings are emitted in monotonic TransportWarningKind order.
        for pair in pf.warnings.windows(2) {
            prop_assert!(pair[0].kind <= pair[1].kind);
        }

        // Polling an app that needs push always emits PollingLatency.
        let has_polling_warn = pf
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::PollingLatency);
        prop_assert_eq!(has_polling_warn, !carrier.pushes() && latency_class.needs_push());
    }

    #[test]
    fn transport_suitability_rejects_out_of_range_and_overlapping_carriers(
        bad_tier in (MAX_CARRIER_TIER + 1)..=u8::MAX,
        bad_hz in (MAX_TICK_HZ + 1)..=(MAX_TICK_HZ + 10_000),
        carrier in arb_carrier(),
    ) {
        let overlap = TransportSuitability {
            latency_class: LatencyClass::Interactive,
            target_tick_hz: Some(30),
            max_comfortable_rtt_ms: Some(150),
            min_carrier_tier: Some(1),
            supports_asymmetric: false,
            preferred_carriers: vec![carrier],
            degraded_carriers: vec![carrier],
            degraded_warning: None,
        };
        prop_assert!(overlap.validate().is_err());

        let tier_err = TransportSuitability {
            latency_class: LatencyClass::TurnBased,
            target_tick_hz: None,
            max_comfortable_rtt_ms: None,
            min_carrier_tier: Some(bad_tier),
            supports_asymmetric: true,
            preferred_carriers: Vec::new(),
            degraded_carriers: Vec::new(),
            degraded_warning: None,
        };
        prop_assert!(tier_err.validate().is_err());

        let hz_err = TransportSuitability {
            latency_class: LatencyClass::Realtime,
            target_tick_hz: Some(bad_hz),
            max_comfortable_rtt_ms: None,
            min_carrier_tier: None,
            supports_asymmetric: false,
            preferred_carriers: Vec::new(),
            degraded_carriers: Vec::new(),
            degraded_warning: None,
        };
        prop_assert!(hz_err.validate().is_err());
    }

    #[test]
    fn ecs_workload_fixture_is_deterministic_and_rejects_zero_or_overflow(
        entities in 1_u64..=64,
        updates in 1_u64..=16,
    ) {
        let fixture = EcsWorkloadFixture::new(entities, updates).expect("valid bounded fixture");
        prop_assert_eq!(fixture.entity_count(), entities);
        prop_assert_eq!(fixture.updates_per_batch(), updates);
        prop_assert_eq!(fixture.update_operations_per_batch(), entities * updates);
        prop_assert_eq!(ECS_WORKLOAD_FIXTURE_ID, "entity-iteration-query");
        prop_assert_eq!(ECS_WORKLOAD_FIXTURE_VERSION, "1");

        let digest_a = fixture.digest();
        let digest_b = fixture.digest();
        prop_assert_eq!(&digest_a, &digest_b);
        prop_assert_eq!(digest_a.len(), 64);

        let sum_a = fixture.run_batch().expect("batch run succeeds");
        let sum_b = fixture.run_batch().expect("second batch run succeeds");
        prop_assert_eq!(sum_a, sum_b);

        prop_assert_eq!(
            EcsWorkloadFixture::new(0, updates),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(entities, 0),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(u64::MAX, 2),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );
    }
}
