#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::conformance_kit::{ConformanceSuite, run_core_conformance_kit};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::gemini_platform_declaration;
use id_caps::world_caps::PROVIDER_REGISTRY;

fn sample_gemini_declaration() -> id_caps::platform_declaration::PlatformDeclaration {
    gemini_platform_declaration(ProviderIdentity([0xaa; 32]), 1, 1_700_000_000)
}

#[test]
fn core_conformance_kit_runs_all_four_suites_deterministically() {
    let decl = sample_gemini_declaration();
    let report1 = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
    let report2 = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);

    assert_eq!(report1, report2);
    assert_eq!(report1.platform, "gemini");
    assert_eq!(report1.total, report1.passed + report1.failed);
    assert!(report1.total > 0);
    assert!(
        !report1
            .by_suite(ConformanceSuite::DeclarationMatrix)
            .is_empty()
    );
    assert!(
        !report1
            .by_suite(ConformanceSuite::C1CapabilityHonesty)
            .is_empty()
    );
    assert!(
        !report1
            .by_suite(ConformanceSuite::C3SpecializationHonesty)
            .is_empty()
    );
    assert!(
        !report1
            .by_suite(ConformanceSuite::C4PreflightExpressionOracle)
            .is_empty()
    );
}

#[test]
fn core_conformance_kit_passes_for_canonical_gemini_declaration() {
    let decl = sample_gemini_declaration();
    let report = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
    assert!(
        report.all_passed(),
        "unexpected failures: {:?}",
        report.results
    );
}

#[test]
fn core_conformance_kit_detects_unknown_offered_capability() {
    let mut decl = sample_gemini_declaration();
    decl.offered_capabilities
        .push("bogus.unknown.cap".to_owned());
    let report = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
    assert!(!report.all_passed());
    assert!(report.failed >= 1);
}
