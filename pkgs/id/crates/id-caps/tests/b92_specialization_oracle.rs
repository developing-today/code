#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, evaluate_specializations,
    parse_specializations_toml, validate_specializations,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

const VALID_SPEC_TOML: &str = r#"
[specializations]
schema_version = 1
portable_core = "semantic/1"
default_equivalence = "identical-rules"

[[specializations.entries]]
id = "local-export-folder"
platform = "roc-world"
kind = "local-fs-access"
divergence = "feature-extended"
summary = "Writes exported notes into a dedicated local folder."
affects_other_platforms = false
other_platform_behavior = "Other platforms show notes inline."
requires_capabilities = ["fs.sandbox.write"]
params = { scope = "per-world", max_files = 16 }
"#;

#[test]
fn parses_and_validates_specialization_manifest() {
    let manifest = parse_specializations_toml(VALID_SPEC_TOML).unwrap();
    assert_eq!(manifest.portable_core, PORTABLE_CORE_SEMANTIC_V1);
    assert_eq!(
        manifest.default_equivalence,
        EquivalenceMode::IdenticalRules
    );
    let supported = BTreeSet::from(["roc-world".to_owned(), "roc-web-wasm".to_owned()]);
    validate_specializations(&manifest, Some(&supported), &PROVIDER_REGISTRY).unwrap();
    assert_eq!(manifest.digest_hex().len(), 64);
}

#[test]
fn evaluate_specializations_passes_with_offered_cap_and_fails_when_missing() {
    let manifest = parse_specializations_toml(VALID_SPEC_TOML).unwrap();
    let offered = BTreeSet::from(["fs.sandbox.write".to_owned()]);
    let ok = evaluate_specializations(&manifest, "roc-world", &offered);
    assert!(ok.passes());
    assert_eq!(ok.highest_divergence, DivergenceSeverity::FeatureExtended);
    assert!(!ok.render_parity_card("demo-world").is_empty());

    let missing = evaluate_specializations(&manifest, "roc-world", &BTreeSet::new());
    assert!(!missing.passes());
    assert!(missing.missing_capabilities.contains("fs.sandbox.write"));
}

#[test]
fn divergence_severity_ordinals_and_blocking_rules_match_contract() {
    assert_eq!(DivergenceSeverity::CosmeticOnly.ordinal(), 0);
    assert_eq!(DivergenceSeverity::RulesDivergent.ordinal(), 3);
    assert!(!DivergenceSeverity::FeatureExtended.requires_blocking_interstitial());
    assert!(DivergenceSeverity::RulesDivergent.requires_blocking_interstitial());
}
