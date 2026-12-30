#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::roc_world_platform_declaration;
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, ParityDriftSeverity,
    PlatformParitySnapshot, SPECIALIZATION_SCHEMA_VERSION, SpecializationEntry, SpecializationKind,
    SpecializationManifest, detect_parity_drift, evaluate_specializations,
};

fn sample_manifest(divergence: DivergenceSeverity) -> SpecializationManifest {
    SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: vec![SpecializationEntry {
            id: "kitty-gfx".to_owned(),
            platform: "roc-world".to_owned(),
            kind: SpecializationKind::KittyGraphics,
            divergence,
            summary: "Inline kitty images".to_owned(),
            affects_other_platforms: false,
            other_platform_behavior: "Shows alt-text caption".to_owned(),
            requires_capabilities: vec!["ui.graphics".to_owned()],
            params: BTreeMap::new(),
        }],
    }
}

#[test]
fn specialization_preflight_tracks_missing_capabilities_and_interstitials() {
    let manifest = sample_manifest(DivergenceSeverity::CosmeticOnly);
    assert_eq!(manifest.digest_hex().len(), 64);
    assert_eq!(
        EquivalenceMode::IdenticalRules.wire_name(),
        "identical-rules"
    );
    assert!(!DivergenceSeverity::CosmeticOnly.requires_blocking_interstitial());
    assert!(DivergenceSeverity::RulesDivergent.requires_blocking_interstitial());

    let empty_caps = BTreeSet::new();
    let missing = evaluate_specializations(&manifest, "roc-world", &empty_caps);
    assert!(!missing.passes());
    assert!(missing.missing_capabilities.contains("ui.graphics"));
    assert!(missing.identical_core_rules);
    assert!(!missing.requires_blocking_interstitial);
    assert!(!missing.render_parity_card("lobby").is_empty());

    let offered: BTreeSet<String> = ["ui.graphics".to_owned()].into_iter().collect();
    let ok = evaluate_specializations(&manifest, "roc-world", &offered);
    assert!(ok.passes());
    assert_eq!(ok.active_here.len(), 1);
    assert!(ok.other_platforms.is_empty());
}

#[test]
fn parity_drift_flags_epoch_regression_as_blocking() {
    let manifest = sample_manifest(DivergenceSeverity::CosmeticOnly);
    let identity = ProviderIdentity([3u8; 32]);
    let decl_e2 = roc_world_platform_declaration(identity, 2, 1_700_000_020);
    let decl_e1 = roc_world_platform_declaration(identity, 1, 1_700_000_010);

    let baseline = PlatformParitySnapshot::capture(&manifest, &decl_e2);
    let candidate = PlatformParitySnapshot::capture(&manifest, &decl_e1);
    let report = detect_parity_drift(&baseline, &candidate);

    assert!(report.has_drift());
    assert!(report.has_regressions());
    assert!(report.requires_blocking_action());
    assert_eq!(report.highest_severity, ParityDriftSeverity::Blocking);
    assert!(!report.render_summary().is_empty());
}
