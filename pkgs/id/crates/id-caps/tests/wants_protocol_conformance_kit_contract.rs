//! ABI.md drift audit (Run 118, 2026-12-27T03:05:58Z, base_sha c5d3918d0492): pure safe Rust
//! contract/proptest suite for `id_caps::conformance_kit` with zero `unsafe` blocks,
//! FFI exports, or Roc host shims; zero drift against
//! `pkgs/id/examples/roc-world/ABI.md` and `pkgs/id/examples/roc-web-wasm/ABI.md`.
//! Refs #20792, Refs #20785
//! Contract tests pinning the live `id_caps::conformance_kit` surface against
//! `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` (which currently has zero mentions
//! of `conformance_kit`, `ConformanceSuite`, `ConformanceCaseResult`,
//! `ConformanceReport`, or `run_core_conformance_kit`).
//!
//! Drift findings captured in `EXPOSITION.md` / `PROPOSED_ISSUES.md`:
//! - `WANTS_PROTOCOL.md` omits the 4-suite Track D §8 `ConformanceSuite`
//!   taxonomy (`declaration_matrix`, `c1_capability_honesty`,
//!   `c3_specialization_honesty`, `c4_preflight_expression_oracle`).
//! - `WANTS_PROTOCOL.md` omits the 28-case deterministic core conformance matrix
//!   executed by `run_core_conformance_kit` (3 `DeclarationMatrix`, 8 C1, 4 C3,
//!   13 C4 cases).
//! - `WANTS_PROTOCOL.md` omits the fail-closed count/row agreement rules in
//!   `ConformanceReport::all_passed()` and the exact-coverage contract in
//!   `ConformanceReport::passes_exact_cases()`.

use id_caps::conformance_kit::{
    ConformanceCaseResult, ConformanceReport, ConformanceSuite, run_core_conformance_kit,
};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{gemini_platform_declaration, roc_world_platform_declaration};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const EXPECTED_CORE_MATRIX: [(ConformanceSuite, &str); 28] = [
    (ConformanceSuite::DeclarationMatrix, "decl.valid_v1"),
    (
        ConformanceSuite::DeclarationMatrix,
        "decl.digest_deterministic",
    ),
    (
        ConformanceSuite::DeclarationMatrix,
        "decl.offered_caps_registered",
    ),
    (
        ConformanceSuite::C1CapabilityHonesty,
        "c1.wildcard_fail_closed",
    ),
    (
        ConformanceSuite::C1CapabilityHonesty,
        "c1.unknown_marker_fail_closed",
    ),
    (
        ConformanceSuite::C1CapabilityHonesty,
        "c1.test_probe_fail_closed",
    ),
    (
        ConformanceSuite::C1CapabilityHonesty,
        "c1.embed_isolation_refusal",
    ),
    (
        ConformanceSuite::C1CapabilityHonesty,
        "c1.http_fetch_host_probes",
    ),
    (
        ConformanceSuite::C1CapabilityHonesty,
        "c1.dual_vector_embed_isolation",
    ),
    (
        ConformanceSuite::C1CapabilityHonesty,
        "c1.purity_regression_gate_blocks_escalation",
    ),
    (
        ConformanceSuite::C1CapabilityHonesty,
        "c1.ceiling_audit_flags_unscoped_default",
    ),
    (
        ConformanceSuite::C3SpecializationHonesty,
        "c3.identical_rules_contradiction_rejected",
    ),
    (
        ConformanceSuite::C3SpecializationHonesty,
        "c3.rules_divergent_interstitial",
    ),
    (
        ConformanceSuite::C3SpecializationHonesty,
        "c3.parity_partition_honest",
    ),
    (
        ConformanceSuite::C3SpecializationHonesty,
        "c3.parity_drift_detects_capability_drop_and_epoch_regression",
    ),
    (
        ConformanceSuite::C4PreflightExpressionOracle,
        "c4.pure_app_empty_all_of",
    ),
    (
        ConformanceSuite::C4PreflightExpressionOracle,
        "c4.empty_choice_fail_closed",
    ),
    (
        ConformanceSuite::C4PreflightExpressionOracle,
        "c4.offered_cap_satisfaction",
    ),
    (
        ConformanceSuite::C4PreflightExpressionOracle,
        "c4.unoffered_cap_refused",
    ),
    (
        ConformanceSuite::C4PreflightExpressionOracle,
        "c4.user_denial_overrides_offer",
    ),
    (
        ConformanceSuite::C4PreflightExpressionOracle,
        "c4.any_of_lowest_disclosure_risk",
    ),
    (
        ConformanceSuite::C4PreflightExpressionOracle,
        "c4.prefer_left_to_right",
    ),
    (
        ConformanceSuite::C4PreflightExpressionOracle,
        "c4.optional_preferences_degrade_without_blocking",
    ),
    (
        ConformanceSuite::C4PreflightExpressionOracle,
        "c4.time_tick_interval_direction",
    ),
    (
        ConformanceSuite::C4PreflightExpressionOracle,
        "c4.agreement_digest_deterministic",
    ),
    (
        ConformanceSuite::C4PreflightExpressionOracle,
        "c4.preflight_uncertified_scan_blocks",
    ),
    (
        ConformanceSuite::C4PreflightExpressionOracle,
        "c4.session_agreement_digest_and_remediation",
    ),
    (
        ConformanceSuite::C4PreflightExpressionOracle,
        "c4.silent_narrowing_vs_widening_policy",
    ),
];

#[test]
fn conformance_suite_wire_names_and_ordering_are_pinned() -> Result<(), String> {
    let suites = [
        (
            ConformanceSuite::C1CapabilityHonesty,
            "c1_capability_honesty",
        ),
        (
            ConformanceSuite::C3SpecializationHonesty,
            "c3_specialization_honesty",
        ),
        (
            ConformanceSuite::C4PreflightExpressionOracle,
            "c4_preflight_expression_oracle",
        ),
        (ConformanceSuite::DeclarationMatrix, "declaration_matrix"),
    ];

    for (suite, wire) in suites {
        let encoded =
            serde_json::to_string(&suite).map_err(|err| format!("serialize failed: {err}"))?;
        assert_eq!(encoded, format!("\"{wire}\""));
        let decoded: ConformanceSuite =
            serde_json::from_str(&encoded).map_err(|err| format!("deserialize failed: {err}"))?;
        assert_eq!(decoded, suite);
    }

    assert!(ConformanceSuite::C1CapabilityHonesty < ConformanceSuite::C3SpecializationHonesty);
    assert!(
        ConformanceSuite::C3SpecializationHonesty < ConformanceSuite::C4PreflightExpressionOracle
    );
    assert!(ConformanceSuite::C4PreflightExpressionOracle < ConformanceSuite::DeclarationMatrix);
    Ok(())
}

#[test]
fn core_conformance_kit_emits_exact_28_case_matrix_for_shipped_declarations() -> Result<(), String>
{
    let id = ProviderIdentity([17_u8; 32]);
    let mut reversed_matrix = EXPECTED_CORE_MATRIX;
    reversed_matrix.reverse();

    for decl in [
        gemini_platform_declaration(id, 1, 1_700_000_000),
        roc_world_platform_declaration(id, 1, 1_700_000_000),
    ] {
        let first = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
        let second = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
        assert_eq!(first, second);
        assert_eq!(first.platform, decl.platform);
        assert_eq!(first.total, 28);
        assert_eq!(first.passed, 28);
        assert_eq!(first.failed, 0);
        assert!(first.all_passed());
        assert!(first.passes_exact_cases(&EXPECTED_CORE_MATRIX));
        assert!(first.passes_exact_cases(&reversed_matrix));

        assert_eq!(first.by_suite(ConformanceSuite::DeclarationMatrix).len(), 3);
        assert_eq!(
            first.by_suite(ConformanceSuite::C1CapabilityHonesty).len(),
            8
        );
        assert_eq!(
            first
                .by_suite(ConformanceSuite::C3SpecializationHonesty)
                .len(),
            4
        );
        assert_eq!(
            first
                .by_suite(ConformanceSuite::C4PreflightExpressionOracle)
                .len(),
            13
        );

        let json = serde_json::to_string(&first)
            .map_err(|err| format!("serialize report failed: {err}"))?;
        let decoded: ConformanceReport = serde_json::from_str(&json)
            .map_err(|err| format!("deserialize report failed: {err}"))?;
        assert_eq!(decoded, first);
        assert!(decoded.all_passed());
        assert!(decoded.passes_exact_cases(&EXPECTED_CORE_MATRIX));
    }
    Ok(())
}

#[test]
fn conformance_report_all_passed_and_exact_matrix_fail_closed() {
    let empty = ConformanceReport {
        platform: "empty".to_owned(),
        total: 0,
        passed: 0,
        failed: 0,
        results: Vec::new(),
    };
    assert!(!empty.all_passed());
    assert!(!empty.passes_exact_cases(&[]));

    let single = ConformanceReport {
        platform: "fixture".to_owned(),
        total: 1,
        passed: 1,
        failed: 0,
        results: vec![ConformanceCaseResult {
            id: "decl.valid_v1".to_owned(),
            suite: ConformanceSuite::DeclarationMatrix,
            passed: true,
            detail: "ok".to_owned(),
        }],
    };
    assert!(single.all_passed());
    assert!(single.passes_exact_cases(&[(ConformanceSuite::DeclarationMatrix, "decl.valid_v1")]));

    // Empty expected ID must be refused even if the report itself carries an empty ID.
    let empty_id_report = ConformanceReport {
        results: vec![ConformanceCaseResult {
            id: String::new(),
            suite: ConformanceSuite::DeclarationMatrix,
            passed: true,
            detail: "empty".to_owned(),
        }],
        ..single.clone()
    };
    assert!(empty_id_report.all_passed());
    assert!(!empty_id_report.passes_exact_cases(&[(ConformanceSuite::DeclarationMatrix, "")]));

    // Suite mismatch must be refused.
    assert!(
        !single.passes_exact_cases(&[(ConformanceSuite::C1CapabilityHonesty, "decl.valid_v1")])
    );

    // Count/row tampering must fail closed.
    let bad_failed = ConformanceReport {
        failed: 1,
        ..single.clone()
    };
    let bad_passed = ConformanceReport {
        passed: 0,
        ..single.clone()
    };
    let bad_total = ConformanceReport {
        total: 2,
        ..single.clone()
    };
    let bad_row = ConformanceReport {
        results: vec![ConformanceCaseResult {
            id: "decl.valid_v1".to_owned(),
            suite: ConformanceSuite::DeclarationMatrix,
            passed: false,
            detail: "failed".to_owned(),
        }],
        ..single
    };
    for tampered in [bad_failed, bad_passed, bad_total, bad_row] {
        assert!(!tampered.all_passed());
        assert!(
            !tampered.passes_exact_cases(&[(ConformanceSuite::DeclarationMatrix, "decl.valid_v1")])
        );
    }
}

#[test]
fn unregistered_offered_capability_fails_declaration_matrix_case() {
    let mut decl = roc_world_platform_declaration(ProviderIdentity([21_u8; 32]), 1, 1_700_000_000);
    decl.offered_capabilities
        .push("nonexistent.cap.probe".to_owned());

    let report = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
    assert!(!report.all_passed());
    assert!(report.failed >= 1);
    assert_eq!(report.total, report.passed + report.failed);
    assert!(report.results.iter().any(|row| {
        row.suite == ConformanceSuite::DeclarationMatrix
            && row.id == "decl.offered_caps_registered"
            && !row.passed
    }));
}

fn arb_suite() -> impl Strategy<Value = ConformanceSuite> {
    prop_oneof![
        Just(ConformanceSuite::C1CapabilityHonesty),
        Just(ConformanceSuite::C3SpecializationHonesty),
        Just(ConformanceSuite::C4PreflightExpressionOracle),
        Just(ConformanceSuite::DeclarationMatrix),
    ]
}

proptest! {
    #[test]
    fn conformance_report_invariants_and_json_roundtrip(
        rows in prop::collection::vec((arb_suite(), "[a-z][a-z0-9_.]{1,12}", any::<bool>()), 0..16),
        total_offset in 0_usize..2,
        failed_offset in 0_usize..2,
    ) {
        let results: Vec<ConformanceCaseResult> = rows
            .into_iter()
            .map(|(suite, id, passed)| ConformanceCaseResult {
                id,
                suite,
                passed,
                detail: "prop".to_owned(),
            })
            .collect();
        let actual_total = results.len();
        let actual_passed = results.iter().filter(|r| r.passed).count();
        let actual_failed = actual_total.saturating_sub(actual_passed);

        let report = ConformanceReport {
            platform: "prop-platform".to_owned(),
            total: actual_total.saturating_add(total_offset),
            passed: actual_passed,
            failed: actual_failed.saturating_add(failed_offset),
            results,
        };

        let expected_all_passed = actual_total > 0
            && total_offset == 0
            && failed_offset == 0
            && actual_failed == 0
            && actual_passed == actual_total;
        prop_assert_eq!(report.all_passed(), expected_all_passed);

        let partitioned = report.by_suite(ConformanceSuite::DeclarationMatrix).len()
            + report.by_suite(ConformanceSuite::C1CapabilityHonesty).len()
            + report.by_suite(ConformanceSuite::C3SpecializationHonesty).len()
            + report.by_suite(ConformanceSuite::C4PreflightExpressionOracle).len();
        prop_assert_eq!(partitioned, actual_total);

        let json = serde_json::to_string(&report)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: ConformanceReport = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, report);
    }
}
