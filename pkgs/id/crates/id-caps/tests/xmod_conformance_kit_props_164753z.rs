//! Property-based tests for [`id_caps::conformance_kit`]
//! (Refs #1068, Refs #21984).
//!
//! Verifies [`ConformanceReport::all_passed`] count and row-consistency
//! invariants, order-independent exact-matrix verification in
//! [`ConformanceReport::passes_exact_cases`], lossless suite partitioning in
//! [`ConformanceReport::by_suite`], deterministic end-to-end execution of
//! [`run_core_conformance_kit`] on shipped platform declarations, and JSON
//! serialization round-trips.

use std::collections::BTreeSet;

use id_caps::conformance_kit::{
    ConformanceCaseResult, ConformanceReport, ConformanceSuite, run_core_conformance_kit,
};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    gemini_platform_declaration, roc_world_platform_declaration,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn suite_strategy() -> impl Strategy<Value = ConformanceSuite> {
    prop_oneof![
        Just(ConformanceSuite::C1CapabilityHonesty),
        Just(ConformanceSuite::C3SpecializationHonesty),
        Just(ConformanceSuite::C4PreflightExpressionOracle),
        Just(ConformanceSuite::DeclarationMatrix),
    ]
}

fn case_result_strategy() -> impl Strategy<Value = ConformanceCaseResult> {
    (
        "[a-z0-9._]{0,16}",
        suite_strategy(),
        any::<bool>(),
        "[a-z0-9 ]{0,24}",
    )
        .prop_map(|(id, suite, passed, detail)| ConformanceCaseResult {
            id,
            suite,
            passed,
            detail,
        })
}

fn other_suite(suite: ConformanceSuite) -> ConformanceSuite {
    match suite {
        ConformanceSuite::C1CapabilityHonesty => ConformanceSuite::C3SpecializationHonesty,
        ConformanceSuite::C3SpecializationHonesty => ConformanceSuite::C4PreflightExpressionOracle,
        ConformanceSuite::C4PreflightExpressionOracle => ConformanceSuite::DeclarationMatrix,
        ConformanceSuite::DeclarationMatrix => ConformanceSuite::C1CapabilityHonesty,
    }
}

proptest! {
    #[test]
    fn all_passed_requires_nonempty_consistent_counts_and_all_passing_rows(
        results in prop::collection::vec(case_result_strategy(), 0..=10),
        total in 0usize..=12usize,
        passed in 0usize..=12usize,
        failed in 0usize..=12usize,
    ) {
        let report = ConformanceReport {
            platform: "test-platform".to_owned(),
            total,
            passed,
            failed,
            results: results.clone(),
        };
        let expected = !results.is_empty()
            && total == results.len()
            && passed == total
            && failed == 0
            && results.iter().all(|r| r.passed);
        prop_assert_eq!(report.all_passed(), expected);
    }

    #[test]
    fn passes_exact_cases_is_order_independent_and_rejects_tampering(
        pairs in prop::collection::btree_set((suite_strategy(), "[a-z][a-z0-9._]{1,12}"), 1..=10),
    ) {
        let expected_owned: Vec<(ConformanceSuite, String)> = pairs.into_iter().collect();
        let expected_refs: Vec<(ConformanceSuite, &str)> = expected_owned
            .iter()
            .map(|(s, id)| (*s, id.as_str()))
            .collect();

        // Build passing report in reverse order to verify order independence.
        let results: Vec<ConformanceCaseResult> = expected_owned
            .iter()
            .rev()
            .map(|(suite, id)| ConformanceCaseResult {
                id: id.clone(),
                suite: *suite,
                passed: true,
                detail: "ok".to_owned(),
            })
            .collect();
        let total = results.len();
        let report = ConformanceReport {
            platform: "fixture".to_owned(),
            total,
            passed: total,
            failed: 0,
            results,
        };

        prop_assert!(report.all_passed());
        prop_assert!(report.passes_exact_cases(&expected_refs));

        // Empty expected ID must be rejected.
        if let Some((first_suite, _)) = expected_refs.first().copied() {
            let mut with_empty = expected_refs.clone();
            if let Some(slot) = with_empty.first_mut() {
                *slot = (first_suite, "");
            }
            prop_assert!(!report.passes_exact_cases(&with_empty));
        }

        // Duplicate expected entry must be rejected when len >= 2.
        if expected_refs.len() >= 2 {
            let mut with_dup = expected_refs.clone();
            if let (Some(&first), Some(second)) = (expected_refs.first(), with_dup.get_mut(1)) {
                *second = first;
            }
            prop_assert!(!report.passes_exact_cases(&with_dup));
        }

        // Flipping suite on first row keeps all_passed() true, but breaks passes_exact_cases.
        let mut wrong_suite = report.clone();
        if let Some(first_row) = wrong_suite.results.first_mut() {
            first_row.suite = other_suite(first_row.suite);
        }
        prop_assert!(wrong_suite.all_passed());
        prop_assert!(!wrong_suite.passes_exact_cases(&expected_refs));

        // Marking first row failed breaks both all_passed() and passes_exact_cases().
        let mut failed_row = report;
        if let Some(first_row) = failed_row.results.first_mut() {
            first_row.passed = false;
        }
        prop_assert!(!failed_row.all_passed());
        prop_assert!(!failed_row.passes_exact_cases(&expected_refs));
    }

    #[test]
    fn by_suite_partitions_all_results_without_loss_or_reordering(
        results in prop::collection::vec(case_result_strategy(), 0..=16),
    ) {
        let total = results.len();
        let passed = results.iter().filter(|r| r.passed).count();
        let report = ConformanceReport {
            platform: "partition-test".to_owned(),
            total,
            passed,
            failed: total.saturating_sub(passed),
            results: results.clone(),
        };

        let all_suites = [
            ConformanceSuite::C1CapabilityHonesty,
            ConformanceSuite::C3SpecializationHonesty,
            ConformanceSuite::C4PreflightExpressionOracle,
            ConformanceSuite::DeclarationMatrix,
        ];

        let mut summed = 0usize;
        for suite in all_suites {
            let subset = report.by_suite(suite);
            let expected: Vec<&ConformanceCaseResult> =
                results.iter().filter(|r| r.suite == suite).collect();
            prop_assert_eq!(&subset, &expected);
            summed += subset.len();
        }
        prop_assert_eq!(summed, results.len());
    }

    #[test]
    fn run_core_conformance_kit_is_deterministic_and_covers_all_suites(
        seed_byte in any::<u8>(),
        epoch in 1u64..=1_000u64,
        issued_at in 1_600_000_000u64..=1_900_000_000u64,
        use_gemini in any::<bool>(),
    ) {
        let id = ProviderIdentity([seed_byte; 32]);
        let decl = if use_gemini {
            gemini_platform_declaration(id, epoch, issued_at)
        } else {
            roc_world_platform_declaration(id, epoch, issued_at)
        };

        let r1 = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
        let r2 = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);

        prop_assert_eq!(&r1, &r2);
        prop_assert!(r1.all_passed());
        prop_assert_eq!(r1.platform.as_str(), decl.platform.as_str());
        prop_assert_eq!(r1.failed, 0);
        prop_assert_eq!(r1.passed, r1.total);

        for suite in [
            ConformanceSuite::DeclarationMatrix,
            ConformanceSuite::C1CapabilityHonesty,
            ConformanceSuite::C3SpecializationHonesty,
            ConformanceSuite::C4PreflightExpressionOracle,
        ] {
            prop_assert!(!r1.by_suite(suite).is_empty());
        }

        let unique_ids: BTreeSet<(ConformanceSuite, &str)> = r1
            .results
            .iter()
            .map(|row| (row.suite, row.id.as_str()))
            .collect();
        prop_assert_eq!(unique_ids.len(), r1.total);
    }

    #[test]
    fn conformance_report_and_suite_json_roundtrip(
        suite in suite_strategy(),
        results in prop::collection::vec(case_result_strategy(), 0..=6),
        platform in "[a-z0-9_-]{1,16}",
    ) {
        if let Ok(s) = serde_json::to_string(&suite) {
            let decoded: Result<ConformanceSuite, _> = serde_json::from_str(&s);
            prop_assert_eq!(decoded.ok(), Some(suite));
        } else {
            prop_assert!(false, "ConformanceSuite JSON serialization failed");
        }

        let total = results.len();
        let passed = results.iter().filter(|r| r.passed).count();
        let report = ConformanceReport {
            platform,
            total,
            passed,
            failed: total.saturating_sub(passed),
            results,
        };
        if let Ok(s) = serde_json::to_string(&report) {
            let decoded: Result<ConformanceReport, _> = serde_json::from_str(&s);
            prop_assert_eq!(decoded.ok(), Some(report));
        } else {
            prop_assert!(false, "ConformanceReport JSON serialization failed");
        }
    }
}
