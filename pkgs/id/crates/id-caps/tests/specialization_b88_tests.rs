#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, SPECIALIZATION_SCHEMA_VERSION,
    SpecializationEntry, SpecializationKind, SpecializationManifest, parse_specializations_toml,
};

#[test]
fn divergence_severity_ordering_wire_names_and_interstitial_rule() {
    assert!(
        DivergenceSeverity::CosmeticOnly.ordinal()
            < DivergenceSeverity::ErgonomicEnhanced.ordinal()
    );
    assert!(
        DivergenceSeverity::ErgonomicEnhanced.ordinal()
            < DivergenceSeverity::FeatureExtended.ordinal()
    );
    assert!(
        DivergenceSeverity::FeatureExtended.ordinal()
            < DivergenceSeverity::RulesDivergent.ordinal()
    );

    assert!(!DivergenceSeverity::CosmeticOnly.requires_blocking_interstitial());
    assert!(!DivergenceSeverity::FeatureExtended.requires_blocking_interstitial());
    assert!(DivergenceSeverity::RulesDivergent.requires_blocking_interstitial());
    assert_eq!(
        EquivalenceMode::IdenticalRules.wire_name(),
        "identical-rules"
    );
    assert_eq!(SpecializationKind::RawHtml.wire_name(), "raw-html");
}

#[test]
fn specialization_manifest_canonical_bytes_and_digest_are_deterministic() {
    let manifest = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: vec![SpecializationEntry {
            id: "web-css".to_owned(),
            platform: "roc-web-wasm".to_owned(),
            kind: SpecializationKind::RawCss,
            divergence: DivergenceSeverity::CosmeticOnly,
            summary: "Custom palette".to_owned(),
            affects_other_platforms: false,
            other_platform_behavior: "Default palette".to_owned(),
            requires_capabilities: Vec::new(),
            params: BTreeMap::new(),
        }],
    };

    assert!(!manifest.canonical_bytes().is_empty());
    assert_eq!(manifest.digest(), manifest.digest());
    assert_eq!(manifest.digest_hex().len(), 64);
}

#[test]
fn parse_specializations_toml_rejects_malformed_toml() {
    assert!(parse_specializations_toml("not = [valid toml").is_err());
    assert!(parse_specializations_toml("").is_err());
}
