//! Integration tests for `id_caps::specialization` TOML parsing, canonical
//! digests, equivalence validation, client pre-flight parity cards, and
//! platform upgrade parity drift detection.
//!
//! Refs #18876.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, RESERVED_EXTENSIONS,
};
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, PlatformParitySnapshot,
    SPECIALIZATION_SCHEMA_VERSION, SpecializationEntry, SpecializationError, SpecializationKind,
    SpecializationManifest, detect_parity_drift, detect_upgrade_parity_drift,
    evaluate_specializations, parse_specializations_toml, validate_specializations,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

fn str_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

fn sample_entry(
    id: &str,
    platform: &str,
    kind: SpecializationKind,
    divergence: DivergenceSeverity,
    affects_other_platforms: bool,
    requires_capabilities: &[&str],
) -> SpecializationEntry {
    SpecializationEntry {
        id: id.to_string(),
        platform: platform.to_string(),
        kind,
        divergence,
        summary: format!("Specialization {id} on {platform}"),
        affects_other_platforms,
        other_platform_behavior: "Graceful semantic/1 fallback".to_string(),
        requires_capabilities: requires_capabilities
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
        params: BTreeMap::new(),
    }
}

fn sample_declaration(platform: &str, epoch: u64, offered: &[&str]) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: platform.to_string(),
        identity: ProviderIdentity([9u8; 32]),
        epoch,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 1_767_000_000 + epoch,
        expires_at: None,
        components: vec!["roc-host".to_string()],
        offered_capabilities: offered.iter().map(|s| (*s).to_string()).collect(),
        reserved_extensions: RESERVED_EXTENSIONS
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
    }
}

#[test]
fn toml_parse_validate_and_canonical_digest_are_entry_order_independent() {
    let toml_a = r#"
[specializations]
schema_version = 1
portable_core = "semantic/1"
default_equivalence = "identical-rules"

[[specializations.entries]]
id = "sse-live"
platform = "roc-web-wasm"
kind = "http-sse-stream"
divergence = "ergonomic-enhanced"
summary = "Streams live updates via SSE"
affects_other_platforms = false
other_platform_behavior = "Polls on standard semantic/1 cadence"
requires_capabilities = ["http.fetch"]

[[specializations.entries]]
id = "kitty-art"
platform = "roc-tui"
kind = "kitty-graphics"
divergence = "cosmetic-only"
summary = "Renders inline raster thumbnails"
affects_other_platforms = false
other_platform_behavior = "Renders semantic text labels"
requires_capabilities = ["time.now"]
"#;

    let toml_b = r#"
[specializations]
schema_version = 1
portable_core = "semantic/1"
default_equivalence = "identical-rules"

[[specializations.entries]]
id = "kitty-art"
platform = "roc-tui"
kind = "kitty-graphics"
divergence = "cosmetic-only"
summary = "Renders inline raster thumbnails"
affects_other_platforms = false
other_platform_behavior = "Renders semantic text labels"
requires_capabilities = ["time.now"]

[[specializations.entries]]
id = "sse-live"
platform = "roc-web-wasm"
kind = "http-sse-stream"
divergence = "ergonomic-enhanced"
summary = "Streams live updates via SSE"
affects_other_platforms = false
other_platform_behavior = "Polls on standard semantic/1 cadence"
requires_capabilities = ["http.fetch"]
"#;

    let parsed_a = parse_specializations_toml(toml_a);
    let parsed_b = parse_specializations_toml(toml_b);
    assert!(parsed_a.is_ok());
    assert!(parsed_b.is_ok());

    if let (Ok(a), Ok(b)) = (parsed_a, parsed_b) {
        let supported = str_set(&["roc-web-wasm", "roc-tui"]);
        assert_eq!(
            validate_specializations(&a, Some(&supported), &PROVIDER_REGISTRY),
            Ok(())
        );
        assert_eq!(
            validate_specializations(&b, Some(&supported), &PROVIDER_REGISTRY),
            Ok(())
        );
        assert_eq!(a.digest(), b.digest());
        assert_eq!(a.digest_hex(), b.digest_hex());
        assert_eq!(a.entry_count(), 2);
        assert_eq!(a.entries_for_platform("roc-tui").len(), 1);
        assert_eq!(
            a.max_divergence(),
            Some(DivergenceSeverity::ErgonomicEnhanced)
        );
        assert!(!a.has_blocking_divergence());
    }
}

#[test]
fn validation_rejects_bad_schema_duplicate_ids_whitespace_and_unknown_or_probe_caps() {
    let base_entry = sample_entry(
        "local-cache",
        "roc-world",
        SpecializationKind::LocalFsAccess,
        DivergenceSeverity::FeatureExtended,
        false,
        &["time.now"],
    );

    let bad_version = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION + 1,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_string(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: vec![base_entry.clone()],
    };
    assert_eq!(
        validate_specializations(&bad_version, None, &PROVIDER_REGISTRY),
        Err(SpecializationError::UnsupportedSchemaVersion(
            SPECIALIZATION_SCHEMA_VERSION + 1
        ))
    );

    let bad_core = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: "semantic/2".to_string(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: vec![base_entry.clone()],
    };
    assert_eq!(
        validate_specializations(&bad_core, None, &PROVIDER_REGISTRY),
        Err(SpecializationError::UnsupportedPortableCore(
            "semantic/2".to_string()
        ))
    );

    let empty = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_string(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: Vec::new(),
    };
    assert_eq!(
        validate_specializations(&empty, None, &PROVIDER_REGISTRY),
        Err(SpecializationError::EmptyEntries)
    );

    let dup = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_string(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: vec![base_entry.clone(), base_entry.clone()],
    };
    assert_eq!(
        validate_specializations(&dup, None, &PROVIDER_REGISTRY),
        Err(SpecializationError::DuplicateEntryId(
            "local-cache".to_string()
        ))
    );

    let padded = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_string(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: vec![sample_entry(
            "padded-plat",
            " roc-world",
            SpecializationKind::LocalFsAccess,
            DivergenceSeverity::CosmeticOnly,
            false,
            &["time.now"],
        )],
    };
    assert_eq!(
        validate_specializations(&padded, None, &PROVIDER_REGISTRY),
        Err(SpecializationError::NonCanonicalField {
            entry_id: "padded-plat".to_string(),
            field: "platform",
        })
    );

    let supported = str_set(&["roc-web-wasm"]);
    let unsupported_plat = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_string(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: vec![base_entry],
    };
    assert_eq!(
        validate_specializations(&unsupported_plat, Some(&supported), &PROVIDER_REGISTRY),
        Err(SpecializationError::UnsupportedPlatform {
            entry_id: "local-cache".to_string(),
            platform: "roc-world".to_string(),
        })
    );

    for bad_cap in ["RegistryProbe", "unknown.capability"] {
        let manifest = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_string(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![sample_entry(
                "probe-entry",
                "roc-world",
                SpecializationKind::NativeEngineHook,
                DivergenceSeverity::CosmeticOnly,
                false,
                &[bad_cap],
            )],
        };
        assert_eq!(
            validate_specializations(&manifest, None, &PROVIDER_REGISTRY),
            Err(SpecializationError::UnknownCapability {
                entry_id: "probe-entry".to_string(),
                capability: bad_cap.to_string(),
            })
        );
    }
}

#[test]
fn identical_rules_contradiction_fails_while_platform_divergent_requires_interstitial() {
    let divergent_entry = sample_entry(
        "native-physics",
        "roc-world",
        SpecializationKind::NativeEngineHook,
        DivergenceSeverity::RulesDivergent,
        true,
        &["time.now"],
    );

    let contradictory = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_string(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: vec![divergent_entry.clone()],
    };
    assert!(matches!(
        validate_specializations(&contradictory, None, &PROVIDER_REGISTRY),
        Err(SpecializationError::EquivalenceContradiction { .. })
    ));

    let honest_divergent = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_string(),
        default_equivalence: EquivalenceMode::PlatformDivergent,
        entries: vec![divergent_entry],
    };
    assert_eq!(
        validate_specializations(&honest_divergent, None, &PROVIDER_REGISTRY),
        Ok(())
    );
    assert!(honest_divergent.has_blocking_divergence());

    let preflight =
        evaluate_specializations(&honest_divergent, "roc-world", &str_set(&["time.now"]));
    assert!(preflight.requires_blocking_interstitial);
    assert!(!preflight.identical_core_rules);
    assert!(!preflight.passes());
}

#[test]
fn preflight_evaluation_and_parity_card_track_active_other_and_missing_caps() {
    let manifest = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_string(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: vec![
            sample_entry(
                "web-sse",
                "roc-web-wasm",
                SpecializationKind::HttpSseStream,
                DivergenceSeverity::ErgonomicEnhanced,
                false,
                &["http.fetch", "time.now"],
            ),
            sample_entry(
                "tui-keys",
                "roc-tui",
                SpecializationKind::TerminalKeybindings,
                DivergenceSeverity::CosmeticOnly,
                false,
                &["time.now"],
            ),
        ],
    };

    let ok_preflight = evaluate_specializations(
        &manifest,
        "roc-web-wasm",
        &str_set(&["http.fetch", "time.now"]),
    );
    assert!(ok_preflight.passes());
    assert!(ok_preflight.identical_core_rules);
    assert_eq!(ok_preflight.active_here.len(), 1);
    assert_eq!(ok_preflight.other_platforms.len(), 1);
    assert!(ok_preflight.missing_capabilities.is_empty());

    let card = ok_preflight.render_parity_card("notes-wall");
    assert!(card.contains("[roc-web-wasm] world notes-wall"));
    assert!(card.contains("ergonomic-enhanced"));

    let missing_preflight =
        evaluate_specializations(&manifest, "roc-web-wasm", &str_set(&["time.now"]));
    assert!(!missing_preflight.passes());
    assert_eq!(
        missing_preflight.missing_capabilities,
        str_set(&["http.fetch"])
    );
}

#[test]
fn upgrade_parity_drift_detects_clean_upgrade_epoch_regression_and_platform_mismatch() {
    let manifest = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_string(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: vec![sample_entry(
            "web-sse",
            "roc-web-wasm",
            SpecializationKind::HttpSseStream,
            DivergenceSeverity::ErgonomicEnhanced,
            false,
            &["http.fetch"],
        )],
    };

    let decl_v1 = sample_declaration("roc-web-wasm", 1, &["http.fetch", "time.now"]);
    let decl_v2 = sample_declaration("roc-web-wasm", 2, &["http.fetch", "time.now"]);
    let decl_other = sample_declaration("roc-tui", 2, &["http.fetch", "time.now"]);

    let clean_report = detect_upgrade_parity_drift(&manifest, &decl_v1, &manifest, &decl_v2);
    assert!(!clean_report.has_regressions());
    assert!(!clean_report.requires_blocking_action());

    let regressed_report = detect_upgrade_parity_drift(&manifest, &decl_v2, &manifest, &decl_v1);
    assert!(regressed_report.has_drift());
    assert!(regressed_report.has_regressions());
    assert!(!regressed_report.render_summary().is_empty());

    let snap_web = PlatformParitySnapshot::capture(&manifest, &decl_v1);
    let snap_tui = PlatformParitySnapshot::capture(&manifest, &decl_other);
    let mismatch_report = detect_parity_drift(&snap_web, &snap_tui);
    assert!(mismatch_report.has_drift());
    assert!(mismatch_report.has_regressions());
}
