//! Cross-module property-based invariants across `platform_performance`,
//! `performance_rank`, and `transport_suitability`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, classify, shield_action,
    shield_decision,
};
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, RESERVED_EXTENSIONS, SignedPlatformDeclaration,
};
use id_caps::platform_performance::{
    PERFORMANCE_EVIDENCE_FORMAT_VERSION, PerformanceBudgetStatus, PerformanceEvidenceRefusal,
    PerformanceEvidenceStatus, PlatformPerformanceEvidence, SignedPlatformPerformanceEvidence,
    assess_fixture_update_budget, assess_update_budget, classify_performance_evidence,
};
use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, TransportSuitability, TransportWarningKind, transport_preflight,
};
use proptest::prelude::*;

fn arb_rank() -> impl Strategy<Value = PerformanceRank> {
    proptest::sample::select(PerformanceRank::ALL.to_vec())
}

fn arb_trust() -> impl Strategy<Value = PetnameTrust> {
    proptest::sample::select(vec![
        PetnameTrust::Trusted,
        PetnameTrust::Known,
        PetnameTrust::Stranger,
        PetnameTrust::Untrusted,
    ])
}

fn arb_carrier() -> impl Strategy<Value = DeliveryCarrier> {
    proptest::sample::select(DeliveryCarrier::BEST_FIRST.to_vec())
}

fn arb_latency_class() -> impl Strategy<Value = LatencyClass> {
    proptest::sample::select(vec![
        LatencyClass::Realtime,
        LatencyClass::Interactive,
        LatencyClass::TurnBased,
        LatencyClass::Async,
    ])
}

fn make_signed_decl_and_evidence(
    key_seed: [u8; 32],
    observed_ups: u64,
    host_profile: &str,
    fixture_digest: &str,
) -> (SignedPlatformDeclaration, SignedPlatformPerformanceEvidence) {
    let key = SigningKey::from_bytes(&key_seed);
    let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
    let decl = PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "roc-web".to_owned(),
        identity,
        epoch: 1,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 1_700_000_000,
        expires_at: None,
        components: vec!["renderer".to_owned()],
        offered_capabilities: vec!["time.now".to_owned()],
        reserved_extensions: RESERVED_EXTENSIONS
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
    };
    let signed_decl = SignedPlatformDeclaration::sign(decl, &key);
    let evidence = PlatformPerformanceEvidence {
        format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
        base_declaration_digest: signed_decl.declaration.digest(),
        guest: "demo-guest".to_owned(),
        guest_version: "1.0.0".to_owned(),
        runtime: "wasmtime".to_owned(),
        runtime_version: "24.0.0".to_owned(),
        fixture: "bench-a".to_owned(),
        fixture_version: "1".to_owned(),
        fixture_digest: fixture_digest.to_owned(),
        entity_count: 100,
        update_count: 1_000,
        query_profile: vec!["q1".to_owned()],
        component_access: vec!["pos".to_owned()],
        host_profile: host_profile.to_owned(),
        cpu_model: "generic-x86_64".to_owned(),
        cpu_cores: 4,
        memory_bytes: 8 * 1024 * 1024 * 1024,
        os_release: "linux-6.12".to_owned(),
        minimum_updates_per_second: observed_ups,
        sample_count: 5,
        measurement_window_ms: 1_000,
    };
    let signed_ev = SignedPlatformPerformanceEvidence::sign(evidence, &key);
    (signed_decl, signed_ev)
}

proptest! {
    #[test]
    fn performance_rank_monotone_and_shield_decision_consistent(
        mem in 0u64..=10_000_000_000u64,
        fuel in 0u64..=20_000_000u64,
        blob in 0u64..=2_000_000_000u64,
        media in 0u64..=100_000u64,
        delta in 0u64..=1_000_000u64,
        minimum in arb_rank(),
        trust in arb_trust(),
    ) {
        let m1 = PerformanceMeasurement {
            wasm_memory_bytes: mem,
            per_tick_fuel: fuel,
            blob_download_bytes: blob,
            media_complexity: media,
        };
        let m2 = PerformanceMeasurement {
            wasm_memory_bytes: mem.saturating_add(delta),
            per_tick_fuel: fuel.saturating_add(delta),
            blob_download_bytes: blob.saturating_add(delta),
            media_complexity: media.saturating_add(delta),
        };
        let r1 = classify(&m1);
        let r2 = classify(&m2);
        prop_assert!(r2 >= r1, "higher resource usage must never improve PerformanceRank");

        let act = shield_action(r1, minimum, trust);
        let dec = shield_decision(&m1, minimum, trust);
        prop_assert_eq!(dec.action, act);
        prop_assert_eq!(dec.rank, r1);
        prop_assert_eq!(dec.minimum, minimum);
        prop_assert_eq!(dec.trust, trust);

        if r1 <= minimum {
            prop_assert_eq!(act, ShieldAction::Show);
        }
    }

    #[test]
    fn signed_performance_evidence_budget_threshold_and_tamper_rejection(
        key_seed in any::<[u8; 32]>(),
        observed_ups in 1u64..=100_000u64,
        required_ups in 1u64..=100_000u64,
        flip_idx in 0usize..64usize,
    ) {
        let digest = "a".repeat(64);
        let (decl, mut ev) =
            make_signed_decl_and_evidence(key_seed, observed_ups, "host-alpha", &digest);

        let unknown = assess_update_budget(&decl, None, "host-alpha", required_ups);
        prop_assert_eq!(unknown.clone(), PerformanceBudgetStatus::Unknown);
        prop_assert!(!unknown.meets_budget());

        let status = classify_performance_evidence(&decl, Some(&ev))
            .expect("valid signed evidence must verify");
        prop_assert!(matches!(status, PerformanceEvidenceStatus::Verified(_)));

        let budget = assess_update_budget(&decl, Some(&ev), "host-alpha", required_ups);
        prop_assert_eq!(budget.meets_budget(), observed_ups >= required_ups);

        let fixture_ok =
            assess_fixture_update_budget(&decl, Some(&ev), "host-alpha", &digest, required_ups);
        prop_assert_eq!(fixture_ok.meets_budget(), observed_ups >= required_ups);

        let wrong_host = assess_update_budget(&decl, Some(&ev), "host-beta", required_ups);
        prop_assert!(matches!(
            wrong_host,
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::HostProfileMismatch { .. })
        ), "expected Refused");

        let bad_digest =
            assess_fixture_update_budget(&decl, Some(&ev), "host-alpha", "not-hex", required_ups);
        prop_assert!(matches!(
            bad_digest,
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::InvalidField(
                "expected_fixture_digest"
            ))
        ));

        ev.signature[flip_idx] ^= 0x01;
        let tampered = assess_update_budget(&decl, Some(&ev), "host-alpha", required_ups);
        prop_assert_eq!(
            tampered,
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::BadSignature)
        );
    }

    #[test]
    fn transport_suitability_validation_and_preflight_blocking_invariants(
        latency_class in arb_latency_class(),
        tick_hz in proptest::option::of(1u32..=MAX_TICK_HZ),
        max_rtt in proptest::option::of(1u32..=MAX_COMFORTABLE_RTT_MS),
        min_tier in proptest::option::of(0u8..=MAX_CARRIER_TIER),
        supports_asymmetric in any::<bool>(),
        client_carrier in arb_carrier(),
        client_rtt in proptest::option::of(0u32..=120_000u32),
        client_tier in proptest::option::of(0u8..=MAX_CARRIER_TIER),
        poll_ms in proptest::option::of(1u32..=10_000u32),
    ) {
        // Production validation: an async app declares no target_tick_hz.
        let tick_hz = if latency_class == LatencyClass::Async { None } else { tick_hz };
        let suitability = TransportSuitability {
            latency_class,
            target_tick_hz: tick_hz,
            max_comfortable_rtt_ms: max_rtt,
            min_carrier_tier: min_tier,
            supports_asymmetric,
            preferred_carriers: vec![DeliveryCarrier::Quic],
            degraded_carriers: vec![DeliveryCarrier::Poll],
            degraded_warning: Some("degraded transport".to_owned()),
        };
        prop_assert!(suitability.validate().is_ok());

        let client = ClientTransport {
            carrier: client_carrier,
            poll_interval_ms: poll_ms,
            rtt_ms: client_rtt,
            carrier_tier: client_tier,
        };
        let preflight = transport_preflight(&suitability, &client);
        let has_below_min = preflight
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::BelowMinTier);
        prop_assert_eq!(preflight.blocks(), has_below_min);

        for hint in &preflight.upgrade_hints {
            prop_assert!(DeliveryCarrier::BEST_FIRST.contains(hint));
        }
    }

    #[test]
    fn transport_suitability_rejects_out_of_range_bounds(
        bad_tick in (MAX_TICK_HZ + 1)..=(MAX_TICK_HZ + 5_000),
        bad_tier in (MAX_CARRIER_TIER + 1)..=u8::MAX,
    ) {
        let s_tick = TransportSuitability {
            latency_class: LatencyClass::Realtime,
            target_tick_hz: Some(bad_tick),
            max_comfortable_rtt_ms: None,
            min_carrier_tier: None,
            supports_asymmetric: true,
            preferred_carriers: Vec::new(),
            degraded_carriers: Vec::new(),
            degraded_warning: None,
        };
        prop_assert!(s_tick.validate().is_err());

        let s_tier = TransportSuitability {
            latency_class: LatencyClass::Async,
            target_tick_hz: None,
            max_comfortable_rtt_ms: None,
            min_carrier_tier: Some(bad_tier),
            supports_asymmetric: true,
            preferred_carriers: Vec::new(),
            degraded_carriers: Vec::new(),
            degraded_warning: None,
        };
        prop_assert!(s_tier.validate().is_err());
    }
}
