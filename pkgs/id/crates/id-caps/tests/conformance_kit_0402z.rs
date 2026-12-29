//! Integration contract tests for `id_caps::conformance_kit` (#18876).
//!
//! Exercises `run_core_conformance_kit` against both `roc-world` and `gemini`
//! platform declarations, verifying all four suite families, deterministic
//! report structure, `passes_exact_cases`, and JSON roundtrip fidelity.

use id_caps::conformance_kit::{
    ConformanceCaseResult, ConformanceReport, ConformanceSuite, run_core_conformance_kit,
};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    gemini_platform_declaration, roc_world_platform_declaration,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn core_conformance_kit_passes_for_roc_world_and_gemini_across_all_four_suites() {
    let id = ProviderIdentity([42_u8; 32]);
    let roc_decl = roc_world_platform_declaration(id, 1, 1_700_000_000);
    let gem_decl = gemini_platform_declaration(id, 1, 1_700_000_000);

    for (expected_name, decl) in [("roc-world", roc_decl), ("gemini", gem_decl)] {
        let report = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
        assert_eq!(report.platform, expected_name);
        assert!(report.all_passed());
        assert_eq!(report.failed, 0);
        assert_eq!(report.passed, report.total);
        assert_eq!(report.results.len(), report.total);

        for suite in [
            ConformanceSuite::DeclarationMatrix,
            ConformanceSuite::C1CapabilityHonesty,
            ConformanceSuite::C3SpecializationHonesty,
            ConformanceSuite::C4PreflightExpressionOracle,
        ] {
            let suite_cases = report.by_suite(suite);
            assert!(!suite_cases.is_empty());
            assert!(suite_cases.iter().all(|case| case.passed));
        }

        let matrix: Vec<(ConformanceSuite, &str)> = report
            .results
            .iter()
            .map(|row| (row.suite, row.id.as_str()))
            .collect();
        assert!(report.passes_exact_cases(&matrix));

        let encoded = serde_json::to_string(&report);
        assert!(encoded.is_ok());
        if let Ok(json_text) = encoded {
            let decoded: Result<ConformanceReport, _> = serde_json::from_str(&json_text);
            assert_eq!(decoded.ok(), Some(report));
        }
    }
}

#[test]
fn conformance_kit_flags_invalid_declaration_and_rejects_inconsistent_reports() {
    let mut bad_decl = roc_world_platform_declaration(
        ProviderIdentity([9_u8; 32]),
        1,
        1_700_000_000,
    );
    bad_decl
        .offered_capabilities
        .push(String::from("nonexistent.cap.0402z"));

    let report = run_core_conformance_kit(&bad_decl, &PROVIDER_REGISTRY);
    assert!(!report.all_passed());
    assert!(report.failed >= 1);

    let empty_report = ConformanceReport {
        platform: String::from("empty"),
        total: 0,
        passed: 0,
        failed: 0,
        results: Vec::new(),
    };
    assert!(!empty_report.all_passed());
    assert!(!empty_report.passes_exact_cases(&[]));

    let single = ConformanceReport {
        platform: String::from("fixture"),
        total: 1,
        passed: 1,
        failed: 0,
        results: vec![ConformanceCaseResult {
            id: String::from("decl.valid_v1"),
            suite: ConformanceSuite::DeclarationMatrix,
            passed: true,
            detail: String::from("ok"),
        }],
    };
    assert!(single.all_passed());
    assert!(single.passes_exact_cases(&[(ConformanceSuite::DeclarationMatrix, "decl.valid_v1")]));
    assert!(!single.passes_exact_cases(&[(ConformanceSuite::DeclarationMatrix, "")]));
    assert!(!single.passes_exact_cases(&[(ConformanceSuite::C1CapabilityHonesty, "decl.valid_v1")]));
}
