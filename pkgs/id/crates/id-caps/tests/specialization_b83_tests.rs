#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, SPECIALIZATION_SCHEMA_VERSION,
    SpecializationEntry, SpecializationKind, SpecializationManifest,
};

#[test]
fn divergence_severity_ordering_and_interstitial_threshold() {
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
    assert!(DivergenceSeverity::RulesDivergent.requires_blocking_interstitial());
}

#[test]
fn specialization_wire_names_are_non_empty_and_distinct() {
    assert_eq!(SPECIALIZATION_SCHEMA_VERSION, 1);
    assert_eq!(PORTABLE_CORE_SEMANTIC_V1, "semantic/1");
    assert_ne!(
        EquivalenceMode::IdenticalRules.wire_name(),
        EquivalenceMode::PlatformDivergent.wire_name()
    );
    assert_ne!(
        SpecializationKind::RawHtml.wire_name(),
        SpecializationKind::KittyGraphics.wire_name()
    );
    assert_ne!(
        SpecializationKind::LocalFsAccess.wire_name(),
        SpecializationKind::NativeEngineHook.wire_name()
    );
}

#[test]
fn specialization_manifest_serde_roundtrip() {
    let manifest = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: vec![SpecializationEntry {
            id: "spec-1".to_owned(),
            platform: "web".to_owned(),
            kind: SpecializationKind::RawCss,
            divergence: DivergenceSeverity::CosmeticOnly,
            summary: "custom accent tokens".to_owned(),
            affects_other_platforms: false,
            other_platform_behavior: "default palette".to_owned(),
            requires_capabilities: vec![],
            params: BTreeMap::new(),
        }],
    };
    let json = serde_json::to_string(&manifest).expect("serialize manifest");
    let back: SpecializationManifest = serde_json::from_str(&json).expect("deserialize manifest");
    assert_eq!(back, manifest);
}
