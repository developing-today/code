//! Property-based tests for `account_quota`, `specialization`, and
//! `platform_performance_fixture`.
//!
//! Covers account quota validation and fuel-rate window monotonicity/overflow
//! safety, specialization manifest canonicalization/partitioning/parity-drift
//! invariants, and ECS workload fixture bounds and exact algebraic sum checks.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use id_caps::account_quota::{AccountQuotas, FUEL_RATE_WINDOW, FuelRateBudget};
use id_caps::platform_performance_fixture::{EcsWorkloadFixture, PerformanceFixtureError};
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, ParityDriftFinding,
    ParityDriftSeverity, PlatformParitySnapshot, SPECIALIZATION_SCHEMA_VERSION,
    SpecializationEntry, SpecializationError, SpecializationKind, SpecializationManifest,
    detect_parity_drift, evaluate_specializations, validate_specializations,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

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

fn arb_non_divergent_severity() -> impl Strategy<Value = DivergenceSeverity> {
    prop_oneof![
        Just(DivergenceSeverity::CosmeticOnly),
        Just(DivergenceSeverity::ErgonomicEnhanced),
        Just(DivergenceSeverity::FeatureExtended),
    ]
}

fn make_entry(
    id: &str,
    platform: &str,
    kind: SpecializationKind,
    divergence: DivergenceSeverity,
    req_cap: Option<&str>,
) -> SpecializationEntry {
    SpecializationEntry {
        id: id.to_owned(),
        platform: platform.to_owned(),
        kind,
        divergence,
        summary: format!("summary for {id}"),
        affects_other_platforms: false,
        other_platform_behavior: "portable fallback".to_owned(),
        requires_capabilities: req_cap.into_iter().map(str::to_owned).collect(),
        params: BTreeMap::new(),
    }
}

proptest! {
    #[test]
    fn account_quotas_validate_requires_all_positive(
        max_worlds in 0u32..4,
        max_storage_bytes in 0u64..4,
        max_fuel_per_second in 0u64..4,
    ) {
        let q = AccountQuotas {
            max_worlds,
            max_storage_bytes,
            max_fuel_per_second,
        };
        let all_pos = max_worlds > 0 && max_storage_bytes > 0 && max_fuel_per_second > 0;
        prop_assert_eq!(q.validate().is_ok(), all_pos);
    }

    #[test]
    fn fuel_rate_budget_enforces_limit_window_rollover_and_overflow(
        limit in 1u64..10_000,
        charges in prop::collection::vec((0u64..5_000, 0u64..1_500), 1..20),
    ) {
        let mut budget = FuelRateBudget::new(limit);
        let mut now = Instant::now();
        let mut expected_total: u64 = 0;
        let mut expected_refusals: u64 = 0;

        for (fuel, advance_ms) in charges {
            now += Duration::from_millis(advance_ms);
            let before_window = budget.charged_in_window();
            match budget.try_charge(now, fuel) {
                Ok(()) => {
                    expected_total = expected_total.saturating_add(fuel);
                    prop_assert!(budget.charged_in_window() <= limit);
                }
                Err(refusal) => {
                    expected_refusals += 1;
                    prop_assert_eq!(refusal.limit_per_second, limit);
                    prop_assert_eq!(refusal.requested_fuel, fuel);
                    // Current contract: try_charge rolls the window
                    // before attempting the charge, so a refused charge
                    // may still have reset the window total to 0.
                    prop_assert!(
                        budget.charged_in_window() == before_window
                            || budget.charged_in_window() == 0
                    );
                }
            }
        }
        prop_assert_eq!(budget.total_charged(), expected_total);
        prop_assert_eq!(budget.refusal_count(), expected_refusals);

        // Overflowing charge fails closed without mutating charged_in_window.
        let rolled = now + FUEL_RATE_WINDOW;
        let _ = budget.try_charge(rolled, 1);
        let window_before = budget.charged_in_window();
        prop_assert!(budget.try_charge(rolled, u64::MAX).is_err());
        prop_assert_eq!(budget.charged_in_window(), window_before);
    }

    #[test]
    fn specialization_manifest_digest_is_permutation_invariant_and_partitions(
        k1 in arb_kind(),
        k2 in arb_kind(),
        d1 in arb_non_divergent_severity(),
        d2 in arb_non_divergent_severity(),
        offer_kv in any::<bool>(),
    ) {
        let e1 = make_entry("spec-a", "roc-world", k1, d1, Some("kv.get"));
        let e2 = make_entry("spec-b", "roc-web-wasm", k2, d2, None);

        let m_fwd = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![e1.clone(), e2.clone()],
        };
        let m_rev = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![e2, e1],
        };

        prop_assert!(validate_specializations(&m_fwd, None, &PROVIDER_REGISTRY).is_ok());
        prop_assert_eq!(m_fwd.canonical_bytes(), m_rev.canonical_bytes());
        prop_assert_eq!(m_fwd.digest(), m_rev.digest());
        prop_assert_eq!(m_fwd.digest_hex().len(), 64);

        let mut offered = BTreeSet::new();
        if offer_kv {
            offered.insert("kv.get".to_owned());
        }
        let pre = evaluate_specializations(&m_fwd, "roc-world", &offered);
        prop_assert_eq!(pre.active_here.len() + pre.other_platforms.len(), m_fwd.entries.len());
        prop_assert_eq!(pre.passes(), offer_kv);
        prop_assert!(!pre.requires_blocking_interstitial);
        prop_assert!(pre.identical_core_rules);
    }

    #[test]
    fn specialization_validation_rejects_bad_schema_and_whitespace_ids(
        bad_ver in (2u32..100),
        pad in "[ \t]{1,3}",
    ) {
        let e = make_entry("spec-a", "roc-world", SpecializationKind::RawCss, DivergenceSeverity::CosmeticOnly, None);
        let bad_schema = SpecializationManifest {
            schema_version: bad_ver,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![e],
        };
        prop_assert!(matches!(
            validate_specializations(&bad_schema, None, &PROVIDER_REGISTRY),
            Err(SpecializationError::UnsupportedSchemaVersion(v)) if v == bad_ver
        ));

        let padded = make_entry(
            &format!("{pad}spec-a"),
            "roc-world",
            SpecializationKind::RawCss,
            DivergenceSeverity::CosmeticOnly,
            None,
        );
        let bad_id = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![padded],
        };
        prop_assert!(matches!(
            validate_specializations(&bad_id, None, &PROVIDER_REGISTRY),
            Err(SpecializationError::NonCanonicalField { field: "id", .. })
        ), "expected None");
    }

    #[test]
    fn parity_drift_flags_platform_mismatch_and_epoch_regression_as_blocking(
        base_epoch in 1u64..10_000,
        delta in 1u64..100,
    ) {
        let e = make_entry("spec-a", "roc-world", SpecializationKind::RawCss, DivergenceSeverity::CosmeticOnly, None);
        let m = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![e],
        };
        let offered = BTreeSet::new();
        let pre = evaluate_specializations(&m, "roc-world", &offered);
        let snap = PlatformParitySnapshot {
            platform: "roc-world".to_owned(),
            declaration_epoch: base_epoch,
            declaration_digest: "0".repeat(64),
            manifest_digest: m.digest(),
            preflight: pre.clone(),
        };

        // Identical snapshot has zero drift.
        let same = detect_parity_drift(&snap, &snap);
        prop_assert!(!same.has_drift());
        prop_assert_eq!(same.highest_severity, ParityDriftSeverity::None);

        // Epoch regression is Blocking.
        let regressed = PlatformParitySnapshot {
            declaration_epoch: base_epoch.saturating_sub(delta).min(base_epoch - 1),
            ..snap.clone()
        };
        let reg_report = detect_parity_drift(&snap, &regressed);
        prop_assert!(reg_report.requires_blocking_action());
        prop_assert!(reg_report
            .findings
            .iter()
            .any(|f| matches!(f, ParityDriftFinding::EpochRegression { .. })), "expected EpochRegression");

        // Platform mismatch is Blocking.
        let other_plat = PlatformParitySnapshot {
            platform: "roc-web-wasm".to_owned(),
            ..snap.clone()
        };
        let plat_report = detect_parity_drift(&snap, &other_plat);
        prop_assert!(plat_report.requires_blocking_action());
        prop_assert!(plat_report
            .findings
            .iter()
            .any(|f| matches!(f, ParityDriftFinding::PlatformMismatch { .. })), "expected PlatformMismatch");
    }

    #[test]
    fn ecs_workload_fixture_bounds_digest_and_exact_batch_sum(
        entities in 1u64..128,
        updates in 1u64..64,
    ) {
        prop_assert!(matches!(
            EcsWorkloadFixture::new(0, updates),
            Err(PerformanceFixtureError::ZeroWork)
        ));
        prop_assert!(matches!(
            EcsWorkloadFixture::new(entities, 0),
            Err(PerformanceFixtureError::ZeroWork)
        ));
        prop_assert!(matches!(
            EcsWorkloadFixture::new(u64::MAX, 2),
            Err(PerformanceFixtureError::WorkCountOverflow)
        ));

        let Ok(fixture) = EcsWorkloadFixture::new(entities, updates) else {
            prop_assert!(false, "expected valid small fixture");
            return Ok(());
        };
        prop_assert_eq!(fixture.entity_count(), entities);
        prop_assert_eq!(fixture.updates_per_batch(), updates);
        prop_assert_eq!(fixture.update_operations_per_batch(), entities * updates);
        prop_assert_eq!(fixture.digest().len(), 64);

        let Ok(observed) = fixture.run_batch() else {
            prop_assert!(false, "expected run_batch to succeed");
            return Ok(());
        };
        let expected = (0..entities).fold(0u64, |acc, id| {
            let velocity = (id % 17) + 1;
            acc.wrapping_add(id.wrapping_add(updates.wrapping_mul(velocity)))
        });
        prop_assert_eq!(observed, expected);
    }
}
