#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_expr::ParamVal;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::roc_world_platform_declaration;
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, ParityDriftFinding,
    ParityDriftSeverity, PlatformParitySnapshot, SPECIALIZATION_SCHEMA_VERSION,
    SpecializationEntry, SpecializationError, SpecializationKind, SpecializationManifest,
    detect_parity_drift, detect_upgrade_parity_drift, evaluate_specializations,
    parse_specializations_toml, validate_specializations,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_equivalence() -> impl Strategy<Value = EquivalenceMode> {
    prop_oneof![
        Just(EquivalenceMode::IdenticalRules),
        Just(EquivalenceMode::PlatformDivergent),
    ]
}

fn arb_kind() -> impl Strategy<Value = SpecializationKind> {
    prop_oneof![
        Just(SpecializationKind::RawHtml),
        Just(SpecializationKind::RawCss),
        Just(SpecializationKind::RawHttpHeaders),
        Just(SpecializationKind::HttpCookies),
        Just(SpecializationKind::HttpSseStream),
        Just(SpecializationKind::KittyGraphics),
        Just(SpecializationKind::KittyKeyboard),
        Just(SpecializationKind::TerminalKeybindings),
        Just(SpecializationKind::GeminiClientCert),
        Just(SpecializationKind::LocalFsAccess),
        Just(SpecializationKind::NativeEngineHook),
    ]
}

fn arb_divergence() -> impl Strategy<Value = DivergenceSeverity> {
    prop_oneof![
        Just(DivergenceSeverity::CosmeticOnly),
        Just(DivergenceSeverity::ErgonomicEnhanced),
        Just(DivergenceSeverity::FeatureExtended),
        Just(DivergenceSeverity::RulesDivergent),
    ]
}

fn arb_non_divergent() -> impl Strategy<Value = DivergenceSeverity> {
    prop_oneof![
        Just(DivergenceSeverity::CosmeticOnly),
        Just(DivergenceSeverity::ErgonomicEnhanced),
        Just(DivergenceSeverity::FeatureExtended),
    ]
}

fn arb_platform() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("roc-world".to_owned()),
        Just("roc-web-wasm".to_owned()),
        Just("kitty".to_owned()),
    ]
}

fn arb_known_cap() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("Screen".to_owned()),
        Just("Key".to_owned()),
        Just("fs.sandbox.write".to_owned()),
    ]
}

fn arb_param_val() -> impl Strategy<Value = ParamVal> {
    prop_oneof![
        "[a-z0-9_-]{1,10}".prop_map(ParamVal::Str),
        (-1000i64..=1000i64).prop_map(ParamVal::Int),
        any::<bool>().prop_map(ParamVal::Bool),
        prop::collection::vec("[a-z]{1,6}", 0..=3).prop_map(ParamVal::StrList),
    ]
}

fn arb_valid_manifest() -> impl Strategy<Value = SpecializationManifest> {
    (
        arb_equivalence(),
        prop::collection::vec(
            (
                arb_platform(),
                arb_kind(),
                arb_divergence(),
                any::<bool>(),
                prop::collection::vec(arb_known_cap(), 0..=3),
                prop::collection::btree_map("[a-z]{1,6}", arb_param_val(), 0..=3),
            ),
            1..=5,
        ),
    )
        .prop_map(|(mode, raw_entries)| {
            let entries = raw_entries
                .into_iter()
                .enumerate()
                .map(|(idx, (platform, kind, div, affects, caps, params))| {
                    let (divergence, affects_other_platforms) = match mode {
                        EquivalenceMode::IdenticalRules => (
                            if div == DivergenceSeverity::RulesDivergent {
                                DivergenceSeverity::FeatureExtended
                            } else {
                                div
                            },
                            false,
                        ),
                        EquivalenceMode::PlatformDivergent => (div, affects),
                    };
                    SpecializationEntry {
                        id: format!("spec-{idx}"),
                        platform,
                        kind,
                        divergence,
                        summary: format!("Summary for entry {idx}"),
                        affects_other_platforms,
                        other_platform_behavior: format!("Fallback behavior {idx}"),
                        requires_capabilities: caps,
                        params,
                    }
                })
                .collect();
            SpecializationManifest {
                schema_version: SPECIALIZATION_SCHEMA_VERSION,
                portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
                default_equivalence: mode,
                entries,
            }
        })
}

fn make_single_entry_manifest(
    mode: EquivalenceMode,
    divergence: DivergenceSeverity,
    affects_other_platforms: bool,
    caps: Vec<String>,
) -> SpecializationManifest {
    SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
        default_equivalence: mode,
        entries: vec![SpecializationEntry {
            id: "export-notes".to_owned(),
            platform: "roc-world".to_owned(),
            kind: SpecializationKind::LocalFsAccess,
            divergence,
            summary: "Writes exported notes locally.".to_owned(),
            affects_other_platforms,
            other_platform_behavior: "Shows notes inline.".to_owned(),
            requires_capabilities: caps,
            params: BTreeMap::new(),
        }],
    }
}

proptest! {
    #[test]
    fn divergence_severity_ordinal_ordering_and_wire_names(
        a in arb_divergence(),
        b in arb_divergence(),
        eq_mode in arb_equivalence(),
        kind in arb_kind(),
    ) {
        prop_assert!(a.ordinal() <= 3);
        prop_assert_eq!(a.cmp(&b), a.ordinal().cmp(&b.ordinal()));
        prop_assert_eq!(
            a.requires_blocking_interstitial(),
            a == DivergenceSeverity::RulesDivergent
        );

        let div_json = serde_json::to_string(&a);
        prop_assert_eq!(div_json.ok(), Some(format!("\"{}\"", a.wire_name())));

        let eq_json = serde_json::to_string(&eq_mode);
        prop_assert_eq!(eq_json.ok(), Some(format!("\"{}\"", eq_mode.wire_name())));

        let kind_json = serde_json::to_string(&kind);
        prop_assert_eq!(kind_json.ok(), Some(format!("\"{}\"", kind.wire_name())));
    }

    #[test]
    fn canonical_bytes_and_digest_invariant_under_permutation(
        manifest in arb_valid_manifest(),
        client_platform in arb_platform(),
        offered_vec in prop::collection::vec(arb_known_cap(), 0..=3),
    ) {
        prop_assert_eq!(
            validate_specializations(&manifest, None, &PROVIDER_REGISTRY),
            Ok(())
        );

        let mut permuted = manifest.clone();
        permuted.entries.reverse();
        for entry in &mut permuted.entries {
            entry.requires_capabilities.reverse();
        }

        prop_assert_eq!(manifest.canonical_bytes(), permuted.canonical_bytes());
        prop_assert_eq!(manifest.digest(), permuted.digest());

        let hex = manifest.digest_hex();
        prop_assert_eq!(hex.len(), 64);
        prop_assert!(hex.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        prop_assert_eq!(hex, permuted.digest_hex());

        let offered: BTreeSet<String> = offered_vec.into_iter().collect();
        prop_assert_eq!(
            evaluate_specializations(&manifest, &client_platform, &offered),
            evaluate_specializations(&permuted, &client_platform, &offered)
        );
    }

    #[test]
    fn validate_specializations_rejects_invalid_boundaries_and_contradictions(
        bad_version in (0u32..=100u32).prop_filter("not v1", |&v| v != SPECIALIZATION_SCHEMA_VERSION),
        bad_core in "[a-z0-9/]{1,12}".prop_filter("not semantic/1", |s| s != PORTABLE_CORE_SEMANTIC_V1),
        non_div in arb_non_divergent(),
        unknown_suffix in "[a-z0-9]{1,8}",
    ) {
        // Unsupported schema version
        let mut m_ver = make_single_entry_manifest(
            EquivalenceMode::IdenticalRules,
            non_div,
            false,
            vec!["Screen".to_owned()],
        );
        m_ver.schema_version = bad_version;
        prop_assert_eq!(
            validate_specializations(&m_ver, None, &PROVIDER_REGISTRY),
            Err(SpecializationError::UnsupportedSchemaVersion(bad_version))
        );

        // Unsupported portable core
        let mut m_core = make_single_entry_manifest(
            EquivalenceMode::IdenticalRules,
            non_div,
            false,
            vec!["Screen".to_owned()],
        );
        m_core.portable_core = bad_core.clone();
        prop_assert_eq!(
            validate_specializations(&m_core, None, &PROVIDER_REGISTRY),
            Err(SpecializationError::UnsupportedPortableCore(bad_core))
        );

        // Empty entries
        let mut m_empty = make_single_entry_manifest(
            EquivalenceMode::IdenticalRules,
            non_div,
            false,
            vec![],
        );
        m_empty.entries.clear();
        prop_assert_eq!(
            validate_specializations(&m_empty, None, &PROVIDER_REGISTRY),
            Err(SpecializationError::EmptyEntries)
        );

        // Duplicate entry id
        let mut m_dup = make_single_entry_manifest(
            EquivalenceMode::IdenticalRules,
            non_div,
            false,
            vec![],
        );
        let dup_entry = m_dup.entries[0].clone();
        m_dup.entries.push(dup_entry);
        prop_assert_eq!(
            validate_specializations(&m_dup, None, &PROVIDER_REGISTRY),
            Err(SpecializationError::DuplicateEntryId("export-notes".to_owned()))
        );

        // Non-canonical whitespace in id or platform
        let mut m_ws = make_single_entry_manifest(
            EquivalenceMode::IdenticalRules,
            non_div,
            false,
            vec![],
        );
        m_ws.entries[0].platform = " roc-world".to_owned();
        prop_assert_eq!(
            validate_specializations(&m_ws, None, &PROVIDER_REGISTRY),
            Err(SpecializationError::NonCanonicalField {
                entry_id: "export-notes".to_owned(),
                field: "platform",
            })
        );

        // Unsupported platform when supported_platforms is provided
        let m_plat = make_single_entry_manifest(
            EquivalenceMode::IdenticalRules,
            non_div,
            false,
            vec![],
        );
        let supported = BTreeSet::from(["roc-web-wasm".to_owned()]);
        prop_assert_eq!(
            validate_specializations(&m_plat, Some(&supported), &PROVIDER_REGISTRY),
            Err(SpecializationError::UnsupportedPlatform {
                entry_id: "export-notes".to_owned(),
                platform: "roc-world".to_owned(),
            })
        );

        // Unknown / wildcard / probe capabilities
        let unknown_cap = format!("unknown.cap.{unknown_suffix}");
        for bad_cap in ["*", "<unknown>", "RegistryProbe", unknown_cap.as_str()] {
            let m_cap = make_single_entry_manifest(
                EquivalenceMode::IdenticalRules,
                non_div,
                false,
                vec![bad_cap.to_owned()],
            );
            prop_assert_eq!(
                validate_specializations(&m_cap, None, &PROVIDER_REGISTRY),
                Err(SpecializationError::UnknownCapability {
                    entry_id: "export-notes".to_owned(),
                    capability: bad_cap.to_owned(),
                })
            );
        }

        // Contradictions under IdenticalRules
        let m_div_contra = make_single_entry_manifest(
            EquivalenceMode::IdenticalRules,
            DivergenceSeverity::RulesDivergent,
            false,
            vec![],
        );
        prop_assert!(matches!(
            validate_specializations(&m_div_contra, None, &PROVIDER_REGISTRY),
            Err(SpecializationError::EquivalenceContradiction { .. })
        ), "expected Err");

        let m_affects_contra = make_single_entry_manifest(
            EquivalenceMode::IdenticalRules,
            non_div,
            true,
            vec![],
        );
        prop_assert!(matches!(
            validate_specializations(&m_affects_contra, None, &PROVIDER_REGISTRY),
            Err(SpecializationError::EquivalenceContradiction { .. })
        ), "expected Err");
    }

    #[test]
    fn evaluate_specializations_partition_passes_and_missing_cap_union(
        manifest in arb_valid_manifest(),
        client_platform in arb_platform(),
        offered_vec in prop::collection::vec(arb_known_cap(), 0..=3),
    ) {
        let offered: BTreeSet<String> = offered_vec.into_iter().collect();
        let preflight = evaluate_specializations(&manifest, &client_platform, &offered);

        prop_assert_eq!(preflight.client_platform.clone(), client_platform);
        prop_assert_eq!(
            preflight.active_here.len() + preflight.other_platforms.len(),
            manifest.entries.len()
        );
        prop_assert_eq!(preflight.manifest_digest, manifest.digest());

        let mut union_missing = BTreeSet::new();
        for active in &preflight.active_here {
            union_missing.extend(active.missing_capabilities.iter().cloned());
        }
        prop_assert_eq!(&preflight.missing_capabilities, &union_missing);

        prop_assert_eq!(
            preflight.passes(),
            !preflight.requires_blocking_interstitial && preflight.missing_capabilities.is_empty()
        );

        let expected_max = manifest
            .entries
            .iter()
            .map(|e| e.divergence)
            .max()
            .unwrap_or(DivergenceSeverity::CosmeticOnly);
        prop_assert_eq!(preflight.highest_divergence, expected_max);

        for pair in preflight.active_here.windows(2) {
            prop_assert!(pair[0].id <= pair[1].id);
        }
        for pair in preflight.other_platforms.windows(2) {
            prop_assert!(pair[0].id <= pair[1].id);
        }
    }

    #[test]
    fn render_parity_card_sanitizes_controls_and_bidi_without_extra_rows(
        prefix in "[a-zA-Z]{1,8}",
        suffix in "[a-zA-Z]{1,8}",
        client_platform in arb_platform(),
        offered_vec in prop::collection::vec(arb_known_cap(), 0..=3),
    ) {
        let mut manifest = make_single_entry_manifest(
            EquivalenceMode::IdenticalRules,
            DivergenceSeverity::FeatureExtended,
            false,
            vec!["fs.sandbox.write".to_owned()],
        );
        manifest.entries[0].summary = format!("{prefix}\n\r\t\u{2028}\u{202e}{suffix}");
        manifest.entries[0].other_platform_behavior =
            format!("{prefix}\u{2029}\u{200f}\u{2066}{suffix}");

        let offered: BTreeSet<String> = offered_vec.into_iter().collect();
        let preflight = evaluate_specializations(&manifest, &client_platform, &offered);
        let world_name = format!("{prefix}\n{suffix}\u{200f}");
        let card = preflight.render_parity_card(&world_name);

        let expected_lines = 1
            + usize::from(preflight.requires_blocking_interstitial)
            + preflight.active_here.len()
            + preflight
                .active_here
                .iter()
                .filter(|a| !a.missing_capabilities.is_empty())
                .count()
            + preflight.other_platforms.len();
        prop_assert_eq!(card.lines().count(), expected_lines);

        for ch in ['\u{202e}', '\u{200f}', '\u{2066}', '\u{2028}', '\u{2029}'] {
            prop_assert!(!card.contains(ch));
        }
    }

    #[test]
    fn detect_parity_drift_reflexivity_and_epoch_equivocation_guards(
        manifest in arb_valid_manifest(),
        epoch in 1u64..=10_000u64,
        key_byte in 1u8..=250u8,
    ) {
        let decl = roc_world_platform_declaration(
            ProviderIdentity([key_byte; 32]),
            epoch,
            1_700_000_000,
        );
        let snap = PlatformParitySnapshot::capture(&manifest, &decl);

        // Reflexivity: comparing a snapshot with itself produces zero drift.
        let self_report = detect_parity_drift(&snap, &snap);
        prop_assert!(!self_report.has_drift());
        prop_assert!(!self_report.has_regressions());
        prop_assert!(!self_report.requires_blocking_action());
        prop_assert_eq!(self_report.highest_severity, ParityDriftSeverity::None);
        prop_assert!(self_report.findings.is_empty());

        // Platform mismatch -> Blocking.
        let mut other_plat = snap.clone();
        other_plat.platform = "roc-web-wasm".to_owned();
        let mismatch = detect_parity_drift(&snap, &other_plat);
        prop_assert!(mismatch.requires_blocking_action());
        prop_assert!(mismatch.findings.iter().any(|f| matches!(
            f,
            ParityDriftFinding::PlatformMismatch { .. }
        )), "expected PlatformMismatch");

        // Epoch regression -> Blocking.
        let mut earlier = snap.clone();
        earlier.declaration_epoch = epoch - 1;
        let regressed = detect_parity_drift(&snap, &earlier);
        prop_assert!(regressed.requires_blocking_action());
        prop_assert!(regressed.findings.iter().any(|f| matches!(
            f,
            ParityDriftFinding::EpochRegression { .. }
        )), "expected EpochRegression");

        // Same-epoch equivocation -> Blocking.
        let mut equiv = snap.clone();
        equiv.declaration_digest = "ff".repeat(32);
        if equiv.declaration_digest != snap.declaration_digest {
            let eq_report = detect_parity_drift(&snap, &equiv);
            prop_assert!(eq_report.requires_blocking_action());
            prop_assert!(eq_report.findings.iter().any(|f| matches!(
                f,
                ParityDriftFinding::SameEpochDeclarationEquivocation { .. }
            )), "expected SameEpochDeclarationEquivocation");
        }
    }

    #[test]
    fn detect_upgrade_parity_drift_capability_and_severity_transitions(
        epoch in 1u64..=10_000u64,
        before_div in arb_non_divergent(),
        after_div in arb_divergence(),
    ) {
        let base_manifest = make_single_entry_manifest(
            EquivalenceMode::PlatformDivergent,
            before_div,
            false,
            vec!["fs.sandbox.write".to_owned()],
        );
        let cand_manifest = make_single_entry_manifest(
            EquivalenceMode::PlatformDivergent,
            after_div,
            false,
            vec!["fs.sandbox.write".to_owned()],
        );

        let mut base_decl = roc_world_platform_declaration(
            ProviderIdentity([7u8; 32]),
            epoch,
            1_700_000_000,
        );
        base_decl.offered_capabilities.push("fs.sandbox.write".to_owned());

        let mut cand_decl_dropped = roc_world_platform_declaration(
            ProviderIdentity([7u8; 32]),
            epoch + 1,
            1_700_000_060,
        );
        cand_decl_dropped
            .offered_capabilities
            .retain(|c| c != "fs.sandbox.write");

        let report = detect_upgrade_parity_drift(
            &base_manifest,
            &base_decl,
            &cand_manifest,
            &cand_decl_dropped,
        );

        // Capability dropped while baseline passed -> Blocking.
        prop_assert!(report.findings.iter().any(|f| matches!(
            f,
            ParityDriftFinding::ActiveCapabilityDropped {
                broke_passing_preflight: true,
                ..
            }
        )), "expected ActiveCapabilityDropped");
        prop_assert!(report.requires_blocking_action());
        prop_assert!(report.has_regressions());

        if after_div > before_div {
            prop_assert!(report.findings.iter().any(|f| matches!(
                f,
                ParityDriftFinding::DivergenceSeverityEscalated { .. }
            )), "expected DivergenceSeverityEscalated");
        } else if after_div < before_div {
            prop_assert!(report.findings.iter().any(|f| matches!(
                f,
                ParityDriftFinding::DivergenceSeverityReduced { .. }
            )), "expected DivergenceSeverityReduced");
        }

        let max_sev = report
            .findings
            .iter()
            .map(ParityDriftFinding::severity)
            .max()
            .unwrap_or(ParityDriftSeverity::None);
        prop_assert_eq!(report.highest_severity, max_sev);

        // Restoring the capability on the next epoch emits ActiveCapabilityRestored.
        let mut cand_decl_restored = roc_world_platform_declaration(
            ProviderIdentity([7u8; 32]),
            epoch + 2,
            1_700_000_120,
        );
        cand_decl_restored
            .offered_capabilities
            .push("fs.sandbox.write".to_owned());
        let restored_report = detect_upgrade_parity_drift(
            &base_manifest,
            &cand_decl_dropped,
            &base_manifest,
            &cand_decl_restored,
        );
        prop_assert!(restored_report.findings.iter().any(|f| matches!(
            f,
            ParityDriftFinding::ActiveCapabilityRestored { .. }
        )), "expected ActiveCapabilityRestored");
    }

    #[test]
    fn parse_specializations_toml_round_trip_and_unknown_field_rejection(
        manifest in arb_valid_manifest(),
    ) {
        #[derive(serde::Serialize)]
        struct Wrapper<'a> {
            specializations: &'a SpecializationManifest,
        }

        let encoded = toml::to_string(&Wrapper {
            specializations: &manifest,
        });
        prop_assert!(encoded.is_ok());
        if let Ok(toml_str) = encoded {
            let decoded = parse_specializations_toml(&toml_str);
            prop_assert_eq!(decoded, Ok(manifest));

            let with_unknown = format!("{toml_str}\nextra_top_level = true\n");
            prop_assert!(matches!(
                parse_specializations_toml(&with_unknown),
                Err(SpecializationError::TomlParse(_))
            ));
        }
    }
}
