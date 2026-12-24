//! Print one shipped ID conformance declaration fixture as a JSON report.
//! Run on a verification runner with fixture name `gemini` or `roc-world`.
//! This neither inspects nor certifies a live host.

use std::error::Error;

use id_caps::conformance_kit::ConformanceSuite::*;
use id_caps::conformance_kit::{ConformanceReport, ConformanceSuite, run_core_conformance_kit};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{gemini_platform_declaration, roc_world_platform_declaration};
use id_caps::world_caps::PROVIDER_REGISTRY;
use serde_json::json;

// Pin the expected coverage independently of the reporter. Adding or removing
// a case intentionally requires reviewing the fixture's acceptance matrix.
const FIXTURE_CASES: &[(ConformanceSuite, &str)] = &[
    (DeclarationMatrix, "decl.valid_v1"),
    (DeclarationMatrix, "decl.digest_deterministic"),
    (DeclarationMatrix, "decl.offered_caps_registered"),
    (C1CapabilityHonesty, "c1.wildcard_fail_closed"),
    (C1CapabilityHonesty, "c1.unknown_marker_fail_closed"),
    (C1CapabilityHonesty, "c1.test_probe_fail_closed"),
    (C1CapabilityHonesty, "c1.embed_isolation_refusal"),
    (C1CapabilityHonesty, "c1.http_fetch_host_probes"),
    (C1CapabilityHonesty, "c1.dual_vector_embed_isolation"),
    (
        C1CapabilityHonesty,
        "c1.purity_regression_gate_blocks_escalation",
    ),
    (
        C1CapabilityHonesty,
        "c1.ceiling_audit_flags_unscoped_default",
    ),
    (
        C3SpecializationHonesty,
        "c3.identical_rules_contradiction_rejected",
    ),
    (C3SpecializationHonesty, "c3.rules_divergent_interstitial"),
    (C3SpecializationHonesty, "c3.parity_partition_honest"),
    (
        C3SpecializationHonesty,
        "c3.parity_drift_detects_capability_drop_and_epoch_regression",
    ),
    (C4PreflightExpressionOracle, "c4.pure_app_empty_all_of"),
    (C4PreflightExpressionOracle, "c4.empty_choice_fail_closed"),
    (C4PreflightExpressionOracle, "c4.offered_cap_satisfaction"),
    (C4PreflightExpressionOracle, "c4.unoffered_cap_refused"),
    (
        C4PreflightExpressionOracle,
        "c4.user_denial_overrides_offer",
    ),
    (
        C4PreflightExpressionOracle,
        "c4.any_of_lowest_disclosure_risk",
    ),
    (C4PreflightExpressionOracle, "c4.prefer_left_to_right"),
    (
        C4PreflightExpressionOracle,
        "c4.optional_preferences_degrade_without_blocking",
    ),
    (
        C4PreflightExpressionOracle,
        "c4.time_tick_interval_direction",
    ),
    (
        C4PreflightExpressionOracle,
        "c4.agreement_digest_deterministic",
    ),
    (
        C4PreflightExpressionOracle,
        "c4.preflight_uncertified_scan_blocks",
    ),
    (
        C4PreflightExpressionOracle,
        "c4.session_agreement_digest_and_remediation",
    ),
    (
        C4PreflightExpressionOracle,
        "c4.silent_narrowing_vs_widening_policy",
    ),
];

fn fixture_report(choice: &str) -> Result<ConformanceReport, &'static str> {
    let identity = ProviderIdentity([7; 32]);
    let declaration = match choice {
        "gemini" => gemini_platform_declaration(identity, 1, 1_700_000_000),
        "roc-world" => roc_world_platform_declaration(identity, 1, 1_700_000_000),
        _ => return Err("Unknown fixture; choose gemini or roc-world"),
    };
    Ok(run_core_conformance_kit(&declaration, &PROVIDER_REGISTRY))
}

fn main() -> Result<(), Box<dyn Error>> {
    const USAGE: &str = "Usage: platform_conformance_fixture gemini|roc-world";
    let mut args = std::env::args().skip(1);
    let choice = args.next().ok_or(USAGE)?;
    if args.next().is_some() {
        return Err(USAGE.into());
    }
    let report = fixture_report(&choice)?;
    let exact_coverage_passed = report.passes_exact_cases(FIXTURE_CASES);
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "scope": "shipped_declaration_fixture_only",
            "fixture": choice,
            "live_host_certified": false,
            "exact_coverage_passed": exact_coverage_passed,
            "expected_cases": FIXTURE_CASES.len(),
            "report": report,
        }))?
    );
    if !exact_coverage_passed {
        return Err(
            "Fixture conformance checks failed or case coverage differs from the expected matrix"
                .into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_shipped_fixtures_cover_the_pinned_matrix() {
        for name in ["gemini", "roc-world"] {
            let report = fixture_report(name).unwrap();
            assert!(report.passes_exact_cases(FIXTURE_CASES), "{name}");
        }
    }

    #[test]
    fn a_passing_subset_is_not_exact_coverage() {
        let mut report = fixture_report("roc-world").unwrap();
        report.results.pop().unwrap();
        report.total -= 1;
        report.passed -= 1;
        assert!(report.all_passed());
        assert!(!report.passes_exact_cases(FIXTURE_CASES));
    }
}
