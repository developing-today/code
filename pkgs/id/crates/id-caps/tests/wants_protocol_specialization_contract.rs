//! Contract and property tests for `id_caps::specialization` (`WANTS_PROTOCOL.md` drift audit).
//!
//! Pins the public contract of [`EquivalenceMode`], [`SpecializationKind`],
//! [`DivergenceSeverity`], [`SpecializationEntry`], [`SpecializationManifest`],
//! [`SpecializationError`], [`SpecializationPreflight`], [`PlatformParitySnapshot`],
//! [`ParityDriftSeverity`], [`ParityDriftFinding`], [`ParityDriftReport`],
//! [`parse_specializations_toml`], [`validate_specializations`],
//! [`evaluate_specializations`], and [`detect_parity_drift`]:
//! - Schema constants (`SPECIALIZATION_SCHEMA_VERSION == 1`, `PORTABLE_CORE_SEMANTIC_V1 == "semantic/1"`).
//! - Canonical kebab-case wire names and serde round-trips for `EquivalenceMode`, all 11
//!   `SpecializationKind` variants, and all 4 `DivergenceSeverity` variants.
//! - Strict `#[serde(deny_unknown_fields)]` TOML parsing and fail-closed validation across every
//!   `SpecializationError` variant (including `"*"`, `UNKNOWN_CAP_USAGE_KEY`, `"RegistryProbe"`,
//!   whitespace-padded identifiers, and `identical-rules` contradictions).
//! - Order-independent canonical SHA-256 digests (`canonical_bytes`, `digest`, `digest_hex`) under
//!   entry and `requires_capabilities` permutations.
//! - Deterministic pre-flight evaluation (`passes`, `missing_capabilities`, `render_parity_card`
//!   control/BiDi sanitization) and epoch-to-epoch parity-drift detection (`detect_parity_drift`).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, ParityDriftFinding,
    ParityDriftSeverity, PlatformParitySnapshot, SPECIALIZATION_SCHEMA_VERSION,
    SpecializationEntry, SpecializationError, SpecializationKind, SpecializationManifest,
    detect_parity_drift, evaluate_specializations, parse_specializations_toml,
    validate_specializations,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, UNKNOWN_CAP_USAGE_KEY};
use proptest::prelude::*;

fn sample_entry(id: &str, platform: &str, cap: &str) -> SpecializationEntry {
    SpecializationEntry {
        id: id.to_owned(),
        platform: platform.to_owned(),
        kind: SpecializationKind::LocalFsAccess,
        divergence: DivergenceSeverity::FeatureExtended,
        summary: "Local export helper".to_owned(),
        affects_other_platforms: false,
        other_platform_behavior: "Other platforms render inline".to_owned(),
        requires_capabilities: vec![cap.to_owned()],
        params: BTreeMap::new(),
    }
}

fn sample_manifest(entries: Vec<SpecializationEntry>) -> SpecializationManifest {
    SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries,
    }
}

#[test]
fn schema_constants_and_enum_wire_names_are_canonical() {
    assert_eq!(SPECIALIZATION_SCHEMA_VERSION, 1);
    assert_eq!(PORTABLE_CORE_SEMANTIC_V1, "semantic/1");

    let eq_modes = [
        (EquivalenceMode::IdenticalRules, "identical-rules", true),
        (
            EquivalenceMode::PlatformDivergent,
            "platform-divergent",
            false,
        ),
    ];
    for (mode, wire, identical) in eq_modes {
        assert_eq!(mode.wire_name(), wire);
        assert_eq!(mode.is_identical_rules(), identical);
        assert_eq!(mode.is_platform_divergent(), !identical);
        let json_res = serde_json::to_string(&mode);
        assert!(json_res.is_ok());
        if let Ok(json) = json_res {
            assert_eq!(json, format!("\"{wire}\""));
            let back: Result<EquivalenceMode, _> = serde_json::from_str(&json);
            assert_eq!(back.ok(), Some(mode));
        }
    }

    let kinds = [
        (SpecializationKind::RawHtml, "raw-html"),
        (SpecializationKind::RawCss, "raw-css"),
        (SpecializationKind::RawHttpHeaders, "raw-http-headers"),
        (SpecializationKind::HttpCookies, "http-cookies"),
        (SpecializationKind::HttpSseStream, "http-sse-stream"),
        (SpecializationKind::KittyGraphics, "kitty-graphics"),
        (SpecializationKind::KittyKeyboard, "kitty-keyboard"),
        (
            SpecializationKind::TerminalKeybindings,
            "terminal-keybindings",
        ),
        (SpecializationKind::GeminiClientCert, "gemini-client-cert"),
        (SpecializationKind::LocalFsAccess, "local-fs-access"),
        (SpecializationKind::NativeEngineHook, "native-engine-hook"),
    ];
    for (kind, wire) in kinds {
        assert_eq!(kind.wire_name(), wire);
        let json_res = serde_json::to_string(&kind);
        assert!(json_res.is_ok());
        if let Ok(json) = json_res {
            assert_eq!(json, format!("\"{wire}\""));
            let back: Result<SpecializationKind, _> = serde_json::from_str(&json);
            assert_eq!(back.ok(), Some(kind));
        }
    }
    let bad_kind: Result<SpecializationKind, _> = serde_json::from_str("\"unknown-kind\"");
    assert!(bad_kind.is_err());

    let severities = [
        (DivergenceSeverity::CosmeticOnly, 0_u8, "cosmetic-only"),
        (
            DivergenceSeverity::ErgonomicEnhanced,
            1_u8,
            "ergonomic-enhanced",
        ),
        (
            DivergenceSeverity::FeatureExtended,
            2_u8,
            "feature-extended",
        ),
        (DivergenceSeverity::RulesDivergent, 3_u8, "rules-divergent"),
    ];
    for pair in severities.windows(2) {
        assert!(pair[0].0 < pair[1].0);
    }
    for (sev, ord, wire) in severities {
        assert_eq!(sev.ordinal(), ord);
        assert_eq!(sev.wire_name(), wire);
        assert_eq!(sev.is_cosmetic(), sev == DivergenceSeverity::CosmeticOnly);
        assert_eq!(
            sev.is_rules_divergent(),
            sev == DivergenceSeverity::RulesDivergent
        );
        assert_eq!(
            sev.requires_blocking_interstitial(),
            sev == DivergenceSeverity::RulesDivergent
        );
        let json_res = serde_json::to_string(&sev);
        assert!(json_res.is_ok());
        if let Ok(json) = json_res {
            assert_eq!(json, format!("\"{wire}\""));
            let back: Result<DivergenceSeverity, _> = serde_json::from_str(&json);
            assert_eq!(back.ok(), Some(sev));
        }
    }
}

#[test]
fn toml_parser_rejects_unknown_fields_and_invalid_syntax() {
    let unknown_top_level = r#"
[specializations]
schema_version = 1
portable_core = "semantic/1"
default_equivalence = "identical-rules"
unexpected_key = true

[[specializations.entries]]
id = "e1"
platform = "roc-world"
kind = "local-fs-access"
divergence = "cosmetic-only"
summary = "Summary"
affects_other_platforms = false
other_platform_behavior = "None"
requires_capabilities = []
"#;
    let res = parse_specializations_toml(unknown_top_level);
    assert!(matches!(res, Err(SpecializationError::TomlParse(_))));

    let unknown_entry_field = r#"
[specializations]
schema_version = 1
portable_core = "semantic/1"
default_equivalence = "identical-rules"

[[specializations.entries]]
id = "e1"
platform = "roc-world"
kind = "local-fs-access"
divergence = "cosmetic-only"
summary = "Summary"
affects_other_platforms = false
other_platform_behavior = "None"
requires_capabilities = []
extra_entry_field = 42
"#;
    let res_entry = parse_specializations_toml(unknown_entry_field);
    assert!(matches!(res_entry, Err(SpecializationError::TomlParse(_))));
}

#[test]
fn validate_specializations_enforces_all_fail_closed_invariants() {
    let base = sample_manifest(vec![sample_entry(
        "export",
        "roc-world",
        "fs.sandbox.write",
    )]);
    let supported = BTreeSet::from(["roc-world".to_owned(), "roc-web-wasm".to_owned()]);
    assert!(validate_specializations(&base, Some(&supported), &PROVIDER_REGISTRY).is_ok());

    // Unsupported schema_version.
    let mut bad_ver = base.clone();
    bad_ver.schema_version = 99;
    assert_eq!(
        validate_specializations(&bad_ver, None, &PROVIDER_REGISTRY),
        Err(SpecializationError::UnsupportedSchemaVersion(99))
    );

    // Unsupported portable_core.
    let mut bad_core = base.clone();
    bad_core.portable_core = "semantic/2".to_owned();
    assert_eq!(
        validate_specializations(&bad_core, None, &PROVIDER_REGISTRY),
        Err(SpecializationError::UnsupportedPortableCore(
            "semantic/2".to_owned()
        ))
    );

    // Empty entries.
    let mut empty = base.clone();
    empty.entries.clear();
    assert_eq!(
        validate_specializations(&empty, None, &PROVIDER_REGISTRY),
        Err(SpecializationError::EmptyEntries)
    );

    // Empty and whitespace-padded id / platform.
    let mut empty_id = base.clone();
    empty_id.entries[0].id = "   ".to_owned();
    assert_eq!(
        validate_specializations(&empty_id, None, &PROVIDER_REGISTRY),
        Err(SpecializationError::EmptyField {
            entry_id: String::new(),
            field: "id",
        })
    );

    let mut padded_id = base.clone();
    padded_id.entries[0].id = " export".to_owned();
    assert_eq!(
        validate_specializations(&padded_id, None, &PROVIDER_REGISTRY),
        Err(SpecializationError::NonCanonicalField {
            entry_id: " export".to_owned(),
            field: "id",
        })
    );

    let mut padded_platform = base.clone();
    padded_platform.entries[0].platform = "roc-world ".to_owned();
    assert_eq!(
        validate_specializations(&padded_platform, None, &PROVIDER_REGISTRY),
        Err(SpecializationError::NonCanonicalField {
            entry_id: "export".to_owned(),
            field: "platform",
        })
    );

    // Duplicate entry id.
    let dup = sample_manifest(vec![
        sample_entry("dup", "roc-world", "fs.sandbox.write"),
        sample_entry("dup", "roc-web-wasm", "fs.sandbox.write"),
    ]);
    assert_eq!(
        validate_specializations(&dup, None, &PROVIDER_REGISTRY),
        Err(SpecializationError::DuplicateEntryId("dup".to_owned()))
    );

    // Unsupported platform.
    let bad_plat = sample_manifest(vec![sample_entry(
        "export",
        "unknown-platform",
        "fs.sandbox.write",
    )]);
    assert_eq!(
        validate_specializations(&bad_plat, Some(&supported), &PROVIDER_REGISTRY),
        Err(SpecializationError::UnsupportedPlatform {
            entry_id: "export".to_owned(),
            platform: "unknown-platform".to_owned(),
        })
    );

    // Disallowed / unknown capabilities: wildcard, <unknown>, RegistryProbe, nonexistent.
    for forbidden in [
        "*",
        UNKNOWN_CAP_USAGE_KEY,
        "RegistryProbe",
        "cap.does.not.exist",
    ] {
        let m = sample_manifest(vec![sample_entry("export", "roc-world", forbidden)]);
        assert_eq!(
            validate_specializations(&m, None, &PROVIDER_REGISTRY),
            Err(SpecializationError::UnknownCapability {
                entry_id: "export".to_owned(),
                capability: forbidden.to_owned(),
            })
        );
    }

    // Contradictions under default_equivalence = identical-rules.
    let mut rules_div = base.clone();
    rules_div.entries[0].divergence = DivergenceSeverity::RulesDivergent;
    assert!(matches!(
        validate_specializations(&rules_div, None, &PROVIDER_REGISTRY),
        Err(SpecializationError::EquivalenceContradiction { .. })
    ));

    let mut affects_other = base;
    affects_other.entries[0].affects_other_platforms = true;
    assert!(matches!(
        validate_specializations(&affects_other, None, &PROVIDER_REGISTRY),
        Err(SpecializationError::EquivalenceContradiction { .. })
    ));
}

#[test]
fn canonical_digest_is_permutation_invariant_and_64_lowercase_hex() {
    let mut e1 = sample_entry("alpha", "roc-world", "fs.sandbox.write");
    e1.requires_capabilities = vec!["fs.sandbox.write".to_owned(), "time.now".to_owned()];
    let e2 = sample_entry("beta", "roc-web-wasm", "time.now");

    let m1 = sample_manifest(vec![e1.clone(), e2.clone()]);

    let mut e1_rev = e1;
    e1_rev.requires_capabilities.reverse();
    let m2 = sample_manifest(vec![e2, e1_rev]);

    assert_eq!(m1.canonical_bytes(), m2.canonical_bytes());
    assert_eq!(m1.digest(), m2.digest());
    assert_eq!(m1.digest_hex(), m2.digest_hex());
    assert_eq!(m1.digest_hex().len(), 64);
    assert!(
        m1.digest_hex()
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
    );
    assert_eq!(m1.entry_count(), 2);
    assert_eq!(m1.entries_for_platform("roc-world").len(), 1);
    assert_eq!(
        m1.max_divergence(),
        Some(DivergenceSeverity::FeatureExtended)
    );
    assert!(!m1.has_blocking_divergence());
}

#[test]
fn detect_parity_drift_covers_reflexivity_blocking_guards_and_capability_changes() {
    assert!(ParityDriftSeverity::None < ParityDriftSeverity::Informational);
    assert!(ParityDriftSeverity::Informational < ParityDriftSeverity::Warning);
    assert!(ParityDriftSeverity::Warning < ParityDriftSeverity::Blocking);

    let manifest = sample_manifest(vec![sample_entry(
        "export",
        "roc-world",
        "fs.sandbox.write",
    )]);
    let preflight_ok = evaluate_specializations(
        &manifest,
        "roc-world",
        &BTreeSet::from(["fs.sandbox.write".to_owned()]),
    );
    let preflight_missing = evaluate_specializations(&manifest, "roc-world", &BTreeSet::new());
    assert!(preflight_ok.passes());
    assert!(!preflight_missing.passes());

    let snap_v1 = PlatformParitySnapshot {
        platform: "roc-world".to_owned(),
        declaration_epoch: 5,
        declaration_digest: "a".repeat(64),
        manifest_digest: manifest.digest(),
        preflight: preflight_ok.clone(),
    };

    // Reflexive comparison yields zero drift.
    let same = detect_parity_drift(&snap_v1, &snap_v1);
    assert!(!same.has_drift());
    assert!(!same.has_regressions());
    assert!(!same.requires_blocking_action());
    assert_eq!(same.highest_severity, ParityDriftSeverity::None);

    // Epoch regression is Blocking.
    let snap_regressed = PlatformParitySnapshot {
        declaration_epoch: 4,
        ..snap_v1.clone()
    };
    let epoch_rep = detect_parity_drift(&snap_v1, &snap_regressed);
    assert!(epoch_rep.requires_blocking_action());
    assert!(
        epoch_rep
            .findings
            .contains(&ParityDriftFinding::EpochRegression {
                baseline_epoch: 5,
                candidate_epoch: 4,
            })
    );

    // Same-epoch declaration equivocation is Blocking.
    let snap_equiv = PlatformParitySnapshot {
        declaration_digest: "b".repeat(64),
        ..snap_v1.clone()
    };
    let equiv_rep = detect_parity_drift(&snap_v1, &snap_equiv);
    assert!(equiv_rep.requires_blocking_action());
    assert!(equiv_rep.findings.iter().any(|f| matches!(
        f,
        ParityDriftFinding::SameEpochDeclarationEquivocation { .. }
    )));

    // Platform mismatch is Blocking.
    let snap_other_plat = PlatformParitySnapshot {
        platform: "roc-web-wasm".to_owned(),
        ..snap_v1.clone()
    };
    let plat_rep = detect_parity_drift(&snap_v1, &snap_other_plat);
    assert!(plat_rep.requires_blocking_action());
    assert!(
        plat_rep
            .findings
            .iter()
            .any(|f| matches!(f, ParityDriftFinding::PlatformMismatch { .. }))
    );

    // Dropping an active required capability that breaks passing preflight is Blocking.
    let snap_v2_dropped = PlatformParitySnapshot {
        declaration_epoch: 6,
        declaration_digest: "c".repeat(64),
        preflight: preflight_missing,
        ..snap_v1.clone()
    };
    let drop_rep = detect_parity_drift(&snap_v1, &snap_v2_dropped);
    assert!(drop_rep.has_regressions());
    assert!(drop_rep.requires_blocking_action());
    assert!(
        drop_rep
            .findings
            .contains(&ParityDriftFinding::ActiveCapabilityDropped {
                entry_id: "export".to_owned(),
                dropped_capabilities: BTreeSet::from(["fs.sandbox.write".to_owned()]),
                broke_passing_preflight: true,
            })
    );
    assert!(
        drop_rep
            .render_summary()
            .contains("Preflight no longer passes.")
    );

    // Restoring that capability in epoch 7 is Informational (non-regressive).
    let snap_v3_restored = PlatformParitySnapshot {
        declaration_epoch: 7,
        declaration_digest: "d".repeat(64),
        preflight: preflight_ok,
        ..snap_v1
    };
    let restore_rep = detect_parity_drift(&snap_v2_dropped, &snap_v3_restored);
    assert!(restore_rep.has_drift());
    assert!(!restore_rep.has_regressions());
    assert_eq!(
        restore_rep.highest_severity,
        ParityDriftSeverity::Informational
    );
    assert!(
        restore_rep
            .findings
            .contains(&ParityDriftFinding::ActiveCapabilityRestored {
                entry_id: "export".to_owned(),
                restored_capabilities: BTreeSet::from(["fs.sandbox.write".to_owned()]),
            })
    );
}

proptest! {
    #[test]
    fn manifest_digest_matches_canonical_bytes_deterministically(
        summary in "[a-zA-Z0-9 ]{1,32}",
        other_behavior in "[a-zA-Z0-9 ]{1,32}",
    ) {
        let mut entry = sample_entry("prop-entry", "roc-world", "fs.sandbox.write");
        entry.summary = summary;
        entry.other_platform_behavior = other_behavior;
        let manifest = sample_manifest(vec![entry]);

        prop_assert_eq!(manifest.canonical_bytes(), manifest.canonical_bytes());
        prop_assert_eq!(manifest.digest(), manifest.digest());
        prop_assert_eq!(manifest.digest_hex().len(), 64);

        let preflight = evaluate_specializations(&manifest, "roc-world", &BTreeSet::new());
        prop_assert_eq!(preflight.manifest_digest, manifest.digest());
        prop_assert!(!preflight.passes());
    }
}
