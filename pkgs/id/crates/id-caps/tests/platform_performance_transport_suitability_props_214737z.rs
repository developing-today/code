//! Property-based tests for `platform_performance` and `transport_suitability` invariants.
//!
//! Telemetry:
//! - Active Model: Gemini (generic runtime name)
//! - Run Timestamp: 2026-12-27T21:47:37Z / 2026-12-27T15:47:37-06:00
//! - Seed: Gemini|2026-12-27T21:47:37Z|2026-12-27T15:47:37-06:00
//! - Refs #4403, Refs #25105

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{SignedPlatformDeclaration, gemini_platform_declaration};
use id_caps::platform_performance::{
    PERFORMANCE_EVIDENCE_FORMAT_VERSION, PerformanceEvidenceStatus, PlatformPerformanceEvidence,
    SignedPlatformPerformanceEvidence, assess_update_budget, classify_performance_evidence,
};
use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, TransportSuitability, transport_preflight,
};
use proptest::prelude::*;

fn carrier_strategy() -> impl Strategy<Value = DeliveryCarrier> {
    prop_oneof![
        Just(DeliveryCarrier::Quic),
        Just(DeliveryCarrier::WebSocket),
        Just(DeliveryCarrier::Sse),
        Just(DeliveryCarrier::Poll),
    ]
}

fn latency_class_strategy() -> impl Strategy<Value = LatencyClass> {
    prop_oneof![
        Just(LatencyClass::Realtime),
        Just(LatencyClass::Interactive),
        Just(LatencyClass::TurnBased),
        Just(LatencyClass::Async),
    ]
}

fn sample_evidence(
    declaration: &SignedPlatformDeclaration,
    min_ups: u64,
    samples: u32,
) -> PlatformPerformanceEvidence {
    PlatformPerformanceEvidence {
        format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
        base_declaration_digest: declaration.declaration.digest(),
        guest: "roc-world-example".to_owned(),
        guest_version: "sha256:guest-fixture-v1".to_owned(),
        runtime: "roc-wasm".to_owned(),
        runtime_version: "1.0.0".to_owned(),
        fixture: "ecs-entity-query".to_owned(),
        fixture_version: "1".to_owned(),
        fixture_digest: "a".repeat(64),
        entity_count: 10_000,
        update_count: 100_000,
        query_profile: vec!["position.iter".to_owned()],
        component_access: vec!["position:read".to_owned()],
        host_profile: "runner-x86_64-a".to_owned(),
        cpu_model: "Example CPU".to_owned(),
        cpu_cores: 8,
        memory_bytes: 16 * 1024 * 1024 * 1024,
        os_release: "linux-6.1".to_owned(),
        minimum_updates_per_second: min_ups,
        sample_count: samples,
        measurement_window_ms: 1_000,
    }
}

proptest! {
    #[test]
    fn signed_performance_evidence_verifies_and_rejects_tampering(
        key_bytes in any::<[u8; 32]>(),
        min_ups in 1u64..=1_000_000u64,
        samples in 1u32..=100u32,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let decl = SignedPlatformDeclaration::sign(
            gemini_platform_declaration(
                ProviderIdentity::from_verifying_key(&key.verifying_key()),
                1,
                1_700_000_000,
            ),
            &key,
        );

        prop_assert_eq!(
            classify_performance_evidence(&decl, None),
            Ok(PerformanceEvidenceStatus::Unknown)
        );

        let ev = sample_evidence(&decl, min_ups, samples);
        prop_assert_eq!(ev.canonical_bytes(), ev.canonical_bytes());

        let signed = SignedPlatformPerformanceEvidence::sign(ev, &key);
        prop_assert!(matches!(
            classify_performance_evidence(&decl, Some(&signed)),
            Ok(PerformanceEvidenceStatus::Verified(_))
        ), "expected Ok(PerformanceEvidenceStatus::Verified)");

        let mut tampered = signed;
        tampered.evidence.minimum_updates_per_second = min_ups.saturating_add(1);
        prop_assert!(classify_performance_evidence(&decl, Some(&tampered)).is_err());
    }

    #[test]
    fn performance_update_budget_is_monotonic(
        key_bytes in any::<[u8; 32]>(),
        measured_ups in 1u64..=500_000u64,
        required_ups in 1u64..=500_000u64,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let decl = SignedPlatformDeclaration::sign(
            gemini_platform_declaration(
                ProviderIdentity::from_verifying_key(&key.verifying_key()),
                1,
                1_700_000_000,
            ),
            &key,
        );
        let signed = SignedPlatformPerformanceEvidence::sign(
            sample_evidence(&decl, measured_ups, 5),
            &key,
        );
        let status = assess_update_budget(&decl, Some(&signed), "runner-x86_64-a", required_ups);
        prop_assert_eq!(status.meets_budget(), measured_ups >= required_ups);
    }

    #[test]
    fn transport_suitability_validation_enforces_numeric_bounds(
        class in latency_class_strategy(),
        tick_hz in 0u32..=(MAX_TICK_HZ + 50),
        max_rtt in 0u32..=(MAX_COMFORTABLE_RTT_MS + 500),
        tier in 0u8..=(MAX_CARRIER_TIER + 3),
    ) {
        let mut s: TransportSuitability = toml::from_str("latency_class = \"realtime\"")
            .map_err(|e| TestCaseError::fail(format!("toml parse failed: {e}")))?;
        s.latency_class = class;
        s.target_tick_hz = Some(tick_hz);
        s.max_comfortable_rtt_ms = Some(max_rtt);
        s.min_carrier_tier = Some(tier);

        let valid_tick = (1..=MAX_TICK_HZ).contains(&tick_hz);
        let valid_rtt = (1..=MAX_COMFORTABLE_RTT_MS).contains(&max_rtt);
        // Current contract (transport_suitability.rs): tier 0 is allowed
        // (only tier > MAX_CARRIER_TIER is refused), and an Async app
        // declares no target_tick_hz, so any Some(tick_hz) is refused
        // for Async regardless of range.
        let valid_tier = tier <= MAX_CARRIER_TIER;
        let valid_class_tick = class != LatencyClass::Async;

        prop_assert_eq!(
            s.validate().is_ok(),
            valid_tick && valid_rtt && valid_tier && valid_class_tick
        );
    }

    #[test]
    fn transport_preflight_warns_on_high_rtt_and_composes_with_perf_budget(
        carrier in carrier_strategy(),
        tick_hz in 1u32..=240u32,
        max_rtt in 20u32..=500u32,
        observed_rtt in 1u32..=1_000u32,
        key_bytes in any::<[u8; 32]>(),
    ) {
        for c in DeliveryCarrier::BEST_FIRST {
            prop_assert!(!c.as_str().is_empty());
        }

        let mut decl_ts: TransportSuitability = toml::from_str(
            "latency_class = \"realtime\"\npreferred_carriers = [\"quic\", \"ws\"]\ndegraded_carriers = [\"poll\"]\n",
        )
        .map_err(|e| TestCaseError::fail(format!("toml parse failed: {e}")))?;
        decl_ts.target_tick_hz = Some(tick_hz);
        decl_ts.max_comfortable_rtt_ms = Some(max_rtt);
        prop_assert!(decl_ts.validate().is_ok());

        let client = ClientTransport {
            carrier,
            poll_interval_ms: None,
            rtt_ms: Some(observed_rtt),
            carrier_tier: None,
        };
        let report = transport_preflight(&decl_ts, &client);
        if observed_rtt > max_rtt {
            prop_assert!(!report.warnings.is_empty());
        }

        let key = SigningKey::from_bytes(&key_bytes);
        let pdecl = SignedPlatformDeclaration::sign(
            gemini_platform_declaration(
                ProviderIdentity::from_verifying_key(&key.verifying_key()),
                1,
                1_700_000_000,
            ),
            &key,
        );
        let signed = SignedPlatformPerformanceEvidence::sign(
            sample_evidence(&pdecl, u64::from(tick_hz), 5),
            &key,
        );
        let budget = assess_update_budget(&pdecl, Some(&signed), "runner-x86_64-a", u64::from(tick_hz));
        prop_assert!(budget.meets_budget());
    }
}
