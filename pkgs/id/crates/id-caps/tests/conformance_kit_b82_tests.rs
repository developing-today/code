#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::conformance_kit::{ConformanceSuite, run_core_conformance_kit};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::gemini_platform_declaration;
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn core_conformance_kit_passes_for_gemini_platform_declaration() {
    let decl = gemini_platform_declaration(ProviderIdentity([11u8; 32]), 1, 1_700_000_000);
    let report = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
    assert_eq!(report.platform, "gemini");
    assert!(report.total > 0);
    assert_eq!(report.passed + report.failed, report.total);
    assert!(report.all_passed());
}

#[test]
fn report_partitions_results_by_every_suite() {
    let decl = gemini_platform_declaration(ProviderIdentity([12u8; 32]), 2, 1_700_000_000);
    let report = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
    let suites = [
        ConformanceSuite::DeclarationMatrix,
        ConformanceSuite::C1CapabilityHonesty,
        ConformanceSuite::C3SpecializationHonesty,
        ConformanceSuite::C4PreflightExpressionOracle,
    ];
    let mut sum = 0usize;
    for suite in suites {
        let items = report.by_suite(suite);
        assert!(!items.is_empty());
        sum += items.len();
    }
    assert_eq!(sum, report.total);
}

#[test]
fn report_is_deterministic_across_repeated_runs() {
    let decl = gemini_platform_declaration(ProviderIdentity([13u8; 32]), 1, 1_700_000_000);
    let r1 = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
    let r2 = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
    assert_eq!(r1, r2);
}
