//! Property-based and contract audit tests for `id_caps::specialization` (`095332z`).
//!
//! Covers canonical digest permutation invariance, divergence severity ordering
//! and predicate consistency, fail-closed validation against disallowed
//! capabilities and non-canonical identifiers, pre-flight partition and parity
//! card sanitization, and epoch-to-epoch parity-drift detection.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_expr::ParamVal;
use id_caps::specialization::{
    ActiveSpecialization, DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1,
    ParityDriftFinding, ParityDriftReport, ParityDriftSeverity, PlatformParitySnapshot,
    SPECIALIZATION_SCHEMA_VERSION, SpecializationEntry, SpecializationError, SpecializationKind,
    SpecializationManifest, SpecializationPreflight, detect_parity_drift, evaluate_specializations,
    validate_specializations,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, UNKNOWN_CAP_USAGE_KEY};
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

fn arb_platform() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::from("roc-world")),
        Just(String::from("roc-web-wasm")),
        Just(String::from("kitty")),
        Just(String::from("gemini-tui")),
    ]
}

fn arb_known_cap() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::from("Screen")),
        Just(String::from("Key")),
        Just(String::from("fs.sandbox.write")),
    ]
}

fn arb_param_val() -> impl Strategy<Value = ParamVal> {
    prop_oneof![
        "[a-z0-9_-]{1,10}".prop_map(ParamVal::Str),
        (-500_i64..=500_i64).prop_map(ParamVal::Int),
        any::<bool>().prop_map(ParamVal::Bool),
        prop::collection::vec("[a-z]{1,6}", 0..=3).prop_map(ParamVal::StrList),
    ]
}

fn arb_entry(id_suffix: usize) -> impl Strategy<Value = SpecializationEntry> {
    (
        arb_platform(),
        arb_kind(),
        arb_divergence(),
        "[a-zA-Z0-9 _.-]{1,24}",
        any::<bool>(),
        "[a-zA-Z0-9 _.-]{1,24}",
        prop::collection::vec(arb_known_cap(), 0..=3),
        prop::collection::btree_map("[a-z_]{1,8}", arb_param_val(), 0..=2),
    )
        .prop_map(
            move |(
                platform,
                kind,
                divergence,
                summary,
                affects_other_platforms,
                other_platform_behavior,
                requires_capabilities,
                params,
            )| SpecializationEntry {
                id: format!("spec-{id_suffix}"),
                platform,
                kind,
                divergence,
                summary: format!("s:{summary}"),
                affects_other_platforms,
                other_platform_behavior: format!("o:{other_platform_behavior}"),
                requires_capabilities,
                params,
            },
        )
}

fn arb_manifest() -> impl Strategy<Value = SpecializationManifest> {
    (
        arb_equivalence(),
        arb_entry(0),
        arb_entry(1),
        arb_entry(2),
    )
        .prop_map(|(default_equivalence, e0, e1, e2)| SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: String::from(PORTABLE_CORE_SEMANTIC_V1),
            default_equivalence,
            entries: vec![e0, e1, e2],
        })
}

fn valid_single_entry_manifest(
    id: String,
    platform: String,
    divergence: DivergenceSeverity,
    affects_other_platforms: bool,
    requires_capabilities: Vec<String>,
    default_equivalence: EquivalenceMode,
) -> SpecializationManifest {
    SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: String::from(PORTABLE_CORE_SEMANTIC_V1),
        default_equivalence,
        entries: vec![SpecializationEntry {
            id,
            platform,
            kind: SpecializationKind::KittyGraphics,
            divergence,
            summary: String::from("Inline graphics"),
            affects_other_platforms,
            other_platform_behavior: String::from("Plain text caption"),
            requires_capabilities,
            params: BTreeMap::new(),
        }],
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Reordering manifest entries and per-entry capability lists leaves
    /// `canonical_bytes()`, `digest()`, and `digest_hex()` invariant.
    #[test]
    fn prop_canonical_digest_invariant_under_entry_and_cap_permutation(
        manifest in arb_manifest(),
    ) {
        let mut reversed = manifest.clone();
        reversed.entries.reverse();
        for entry in &mut reversed.entries {
            entry.requires_capabilities.reverse();
        }

        prop_assert_eq!(manifest.canonical_bytes(), reversed.canonical_bytes());
        prop_assert_eq!(manifest.digest(), reversed.digest());

        let hex = manifest.digest_hex();
        prop_assert_eq!(hex.len(), 64);
        prop_assert!(hex.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        prop_assert_eq!(hex, reversed.digest_hex());
    }

    /// `DivergenceSeverity` ordering, ordinals, wire names, and boolean
    /// predicates remain mutually consistent across all pairs.
    #[test]
    fn prop_divergence_severity_ordinal_and_predicates_consistent(
        a in arb_divergence(),
        b in arb_divergence(),
    ) {
        prop_assert_eq!(a.cmp(&b), a.ordinal().cmp(&b.ordinal()));
        prop_assert!(a.ordinal() <= 3);
        prop_assert_eq!(a.requires_blocking_interstitial(), a.is_rules_divergent());
        prop_assert_eq!(a.is_cosmetic(), a.ordinal() == 0);
        prop_assert!(!a.wire_name().is_empty());
        if a != b {
            prop_assert_ne!(a.wire_name(), b.wire_name());
        }
    }

    /// `validate_specializations` fails closed on disallowed capability names,
    /// whitespace-padded identifiers, and `identical-rules` contradictions.
    #[test]
    fn prop_validate_rejects_disallowed_caps_and_noncanonical_fields(
        bad_cap in prop_oneof![
            Just(String::from("*")),
            Just(String::from(UNKNOWN_CAP_USAGE_KEY)),
            Just(String::from("RegistryProbe")),
            "unregistered\\.[a-z]{3,10}",
        ],
        pad in prop_oneof![
            Just(String::from(" ")),
            Just(String::from("\t")),
            Just(String::from("\n")),
        ],
    ) {
        let cap_manifest = valid_single_entry_manifest(
            String::from("cap-check"),
            String::from("roc-world"),
            DivergenceSeverity::CosmeticOnly,
            false,
            vec![bad_cap.clone()],
            EquivalenceMode::IdenticalRules,
        );
        let cap_res = validate_specializations(&cap_manifest, None, &PROVIDER_REGISTRY);
        prop_assert_eq!(
            cap_res,
            Err(SpecializationError::UnknownCapability {
                entry_id: String::from("cap-check"),
                capability: bad_cap,
            })
        );

        let padded_id = format!("spec{pad}id");
        let id_manifest = valid_single_entry_manifest(
            padded_id.clone(),
            String::from("roc-world"),
            DivergenceSeverity::CosmeticOnly,
            false,
            vec![String::from("Screen")],
            EquivalenceMode::IdenticalRules,
        );
        let id_res = validate_specializations(&id_manifest, None, &PROVIDER_REGISTRY);
        prop_assert_eq!(
            id_res,
            Err(SpecializationError::NonCanonicalField {
                entry_id: padded_id,
                field: "id",
            })
        );

        let padded_plat = format!("roc-world{pad}");
        let plat_manifest = valid_single_entry_manifest(
            String::from("plat-check"),
            padded_plat,
            DivergenceSeverity::CosmeticOnly,
            false,
            vec![String::from("Screen")],
            EquivalenceMode::IdenticalRules,
        );
        let plat_res = validate_specializations(&plat_manifest, None, &PROVIDER_REGISTRY);
        prop_assert_eq!(
            plat_res,
            Err(SpecializationError::NonCanonicalField {
                entry_id: String::from("plat-check"),
                field: "platform",
            })
        );

        let contra_manifest = valid_single_entry_manifest(
            String::from("contra-check"),
            String::from("roc-world"),
            DivergenceSeverity::RulesDivergent,
            false,
            vec![String::from("Screen")],
            EquivalenceMode::IdenticalRules,
        );
        let contra_res = validate_specializations(&contra_manifest, None, &PROVIDER_REGISTRY);
        prop_assert!(matches!(
            contra_res,
            Err(SpecializationError::EquivalenceContradiction { .. })
        ));
    }

    /// `evaluate_specializations` partitions all manifest entries cleanly into
    /// `active_here` and `other_platforms`, computes the exact missing
    /// capability union, and sanitizes control/bidi chars in `render_parity_card`.
    #[test]
    fn prop_evaluate_preflight_partition_and_parity_card_sanitization(
        manifest in arb_manifest(),
        client_platform in arb_platform(),
        offered in prop::collection::btree_set(arb_known_cap(), 0..=3),
        world_prefix in "[a-zA-Z0-9_-]{1,10}",
        world_suffix in "[a-zA-Z0-9_-]{1,10}",
    ) {
        let preflight = evaluate_specializations(&manifest, &client_platform, &offered);

        prop_assert_eq!(
            preflight.active_here.len() + preflight.other_platforms.len(),
            manifest.entry_count()
        );
        prop_assert_eq!(preflight.manifest_digest, manifest.digest());
        prop_assert_eq!(
            preflight.passes(),
            !preflight.requires_blocking_interstitial && preflight.missing_capabilities.is_empty()
        );

        let union_missing: BTreeSet<String> = preflight
            .active_here
            .iter()
            .flat_map(|a| a.missing_capabilities.iter().cloned())
            .collect();
        prop_assert_eq!(&preflight.missing_capabilities, &union_missing);

        let expected_max = manifest
            .max_divergence()
            .unwrap_or(DivergenceSeverity::CosmeticOnly);
        prop_assert_eq!(preflight.highest_divergence, expected_max);

        let dirty_world = format!("{world_prefix}\n\r\u{2028}\u{202e}{world_suffix}");
        let card = preflight.render_parity_card(&dirty_world);
        prop_assert!(!card.contains('\r'));
        prop_assert!(!card.contains('\u{2028}'));
        prop_assert!(!card.contains('\u{2029}'));
        prop_assert!(!card.contains('\u{202e}'));
        let expected_first_line_token = format!("{world_prefix}   {world_suffix}");
        prop_assert!(card.contains(&expected_first_line_token));
    }

    /// `detect_parity_drift` is reflexive with zero findings, flags backward
    /// epochs as `EpochRegression` (`Blocking`), flags same-epoch digest
    /// changes as `SameEpochDeclarationEquivocation` (`Blocking`), and flags
    /// cross-platform comparisons as `PlatformMismatch` (`Blocking`).
    #[test]
    fn prop_detect_parity_drift_reflexive_and_blocking_invariants(
        manifest in arb_manifest(),
        platform in arb_platform(),
        base_epoch in 1_u64..=10_000_u64,
        delta in 1_u64..=1_000_u64,
    ) {
        let offered = BTreeSet::from([String::from("Screen"), String::from("Key")]);
        let preflight = evaluate_specializations(&manifest, &platform, &offered);
        let snap = PlatformParitySnapshot {
            platform: platform.clone(),
            declaration_epoch: base_epoch,
            declaration_digest: String::from("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
            manifest_digest: manifest.digest(),
            preflight,
        };

        let same_report = detect_parity_drift(&snap, &snap);
        prop_assert!(!same_report.has_drift());
        prop_assert!(!same_report.has_regressions());
        prop_assert!(!same_report.requires_blocking_action());
        prop_assert_eq!(same_report.highest_severity, ParityDriftSeverity::None);

        let mut regressed = snap.clone();
        regressed.declaration_epoch = base_epoch.saturating_sub(delta).min(base_epoch - 1);
        let reg_report = detect_parity_drift(&snap, &regressed);
        prop_assert!(reg_report.requires_blocking_action());
        prop_assert!(reg_report.findings.iter().any(|f| matches!(
            f,
            ParityDriftFinding::EpochRegression { .. }
        )));

        let mut equivocated = snap.clone();
        equivocated.declaration_digest =
            String::from("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        let eq_report = detect_parity_drift(&snap, &equivocated);
        prop_assert!(eq_report.requires_blocking_action());
        prop_assert!(eq_report.findings.iter().any(|f| matches!(
            f,
            ParityDriftFinding::SameEpochDeclarationEquivocation { .. }
        )));

        let mut mismatched = snap.clone();
        mismatched.platform = format!("{platform}-other");
        let mis_report = detect_parity_drift(&snap, &mismatched);
        prop_assert!(mis_report.requires_blocking_action());
        prop_assert!(mis_report.findings.iter().any(|f| matches!(
            f,
            ParityDriftFinding::PlatformMismatch { .. }
        )));
    }
}

#[test]
fn parity_drift_finding_severity_and_summary_sanitization_contract() {
    let findings = vec![
        ParityDriftFinding::PlatformMismatch {
            baseline_platform: String::from("roc-world\n"),
            candidate_platform: String::from("kitty\u{202e}"),
        },
        ParityDriftFinding::ActiveCapabilityDropped {
            entry_id: String::from("gfx\r\n"),
            dropped_capabilities: BTreeSet::from([String::from("Screen")]),
            broke_passing_preflight: true,
        },
        ParityDriftFinding::ActiveCapabilityDropped {
            entry_id: String::from("gfx-warn"),
            dropped_capabilities: BTreeSet::from([String::from("Key")]),
            broke_passing_preflight: false,
        },
        ParityDriftFinding::ActiveCapabilityRestored {
            entry_id: String::from("gfx-ok"),
            restored_capabilities: BTreeSet::from([String::from("Screen")]),
        },
        ParityDriftFinding::IdenticalCoreRulesLost,
        ParityDriftFinding::BlockingInterstitialIntroduced,
    ];

    for finding in &findings {
        let expected_regression = matches!(
            finding.severity(),
            ParityDriftSeverity::Warning | ParityDriftSeverity::Blocking
        );
        assert_eq!(finding.is_regression(), expected_regression);
    }

    let report = ParityDriftReport {
        platform: String::from("roc-world"),
        baseline_epoch: 1,
        candidate_epoch: 2,
        baseline_manifest_digest: [0_u8; 32],
        candidate_manifest_digest: [1_u8; 32],
        highest_severity: ParityDriftSeverity::Blocking,
        findings,
    };

    let summary = report.render_summary();
    assert!(!summary.contains('\r'));
    assert!(!summary.contains('\u{202e}'));
    assert_eq!(summary.lines().count(), 1 + report.findings.len());
}

#[test]
fn equivalence_mode_and_empty_preflight_smoke_contract() {
    assert!(EquivalenceMode::IdenticalRules.is_identical_rules());
    assert!(!EquivalenceMode::IdenticalRules.is_platform_divergent());
    assert!(EquivalenceMode::PlatformDivergent.is_platform_divergent());
    assert!(!EquivalenceMode::PlatformDivergent.is_identical_rules());

    let preflight = SpecializationPreflight {
        client_platform: String::from("roc-world"),
        highest_divergence: DivergenceSeverity::CosmeticOnly,
        identical_core_rules: true,
        requires_blocking_interstitial: false,
        active_here: vec![ActiveSpecialization {
            id: String::from("gfx"),
            kind: SpecializationKind::KittyGraphics,
            divergence: DivergenceSeverity::CosmeticOnly,
            summary: String::from("Inline images"),
            missing_capabilities: BTreeSet::new(),
        }],
        other_platforms: Vec::new(),
        missing_capabilities: BTreeSet::new(),
        manifest_digest: [0_u8; 32],
    };
    assert!(preflight.passes());
}
