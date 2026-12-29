//! Property-based tests for [`id_caps::specialization`] and
//! [`id_caps::session_synth::platforms`].
//!
//! Covers canonical digest order-invariance, fail-closed validation, pre-flight
//! partitioning and offer monotonicity, parity-card / drift-summary control and
//! bidirectional-format sanitization, epoch-to-epoch parity drift detection,
//! TOML round-trip / `deny_unknown_fields` enforcement, and built-in surface
//! alias symmetry, identity determinism, and conformance invariants.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_expr::ParamVal;
use id_caps::platform_declaration::validate_platform_declaration;
use id_caps::session_synth::platforms::{
    BuiltinSurface, all_builtin_surface_declarations, default_surface_identity,
    platform_aliases_match, verify_all_builtin_surfaces_conformance,
};
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, ParityDriftFinding,
    ParityDriftSeverity, PlatformParitySnapshot, SPECIALIZATION_SCHEMA_VERSION,
    SpecializationEntry, SpecializationError, SpecializationKind, SpecializationManifest,
    detect_parity_drift, detect_upgrade_parity_drift, evaluate_specializations,
    parse_specializations_toml, validate_specializations,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, UNKNOWN_CAP_USAGE_KEY};
use proptest::prelude::*;
use serde::Serialize;

const CATALOG_CAPS: &[&str] = &[
    "Ui",
    "Line",
    "RocJson",
    "RocText",
    "layout.self",
    "embed.slot",
    "form.present",
    "form.result",
    "http.fetch",
    "fs.sandbox.read",
    "fs.sandbox.write",
    "time.now",
    "world.info",
];

const KNOWN_PLATFORMS: &[&str] = &[
    "web_html",
    "web_wasm",
    "cli_terminal",
    "roc-gemini",
    "gopher",
    "world_session",
    "roc-html",
    "roc-web-wasm",
    "roc-stdio",
    "roc-world",
];

fn arb_equivalence_mode() -> impl Strategy<Value = EquivalenceMode> {
    prop_oneof![
        Just(EquivalenceMode::IdenticalRules),
        Just(EquivalenceMode::PlatformDivergent),
    ]
}

fn arb_specialization_kind() -> impl Strategy<Value = SpecializationKind> {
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

fn arb_divergence_severity() -> impl Strategy<Value = DivergenceSeverity> {
    prop_oneof![
        Just(DivergenceSeverity::CosmeticOnly),
        Just(DivergenceSeverity::ErgonomicEnhanced),
        Just(DivergenceSeverity::FeatureExtended),
        Just(DivergenceSeverity::RulesDivergent),
    ]
}

fn arb_non_rules_divergent() -> impl Strategy<Value = DivergenceSeverity> {
    prop_oneof![
        Just(DivergenceSeverity::CosmeticOnly),
        Just(DivergenceSeverity::ErgonomicEnhanced),
        Just(DivergenceSeverity::FeatureExtended),
    ]
}

fn arb_builtin_surface() -> impl Strategy<Value = BuiltinSurface> {
    prop::sample::select(BuiltinSurface::ALL.to_vec())
}

fn arb_catalog_cap() -> impl Strategy<Value = String> {
    prop::sample::select(CATALOG_CAPS).prop_map(str::to_owned)
}

fn arb_known_platform() -> impl Strategy<Value = String> {
    prop::sample::select(KNOWN_PLATFORMS).prop_map(str::to_owned)
}

fn arb_param_val() -> impl Strategy<Value = ParamVal> {
    prop_oneof![
        "[a-z0-9_-]{1,12}".prop_map(ParamVal::Str),
        (-10_000i64..=10_000i64).prop_map(ParamVal::Int),
        any::<bool>().prop_map(ParamVal::Bool),
        prop::collection::vec("[a-z0-9_-]{1,8}", 0..=3).prop_map(ParamVal::StrList),
    ]
}

fn arb_valid_entry(
    index: usize,
    mode: EquivalenceMode,
) -> impl Strategy<Value = SpecializationEntry> {
    let div_strat = match mode {
        EquivalenceMode::IdenticalRules => arb_non_rules_divergent().boxed(),
        EquivalenceMode::PlatformDivergent => arb_divergence_severity().boxed(),
    };
    let affects_strat = match mode {
        EquivalenceMode::IdenticalRules => Just(false).boxed(),
        EquivalenceMode::PlatformDivergent => any::<bool>().boxed(),
    };

    (
        arb_known_platform(),
        arb_specialization_kind(),
        div_strat,
        "[a-zA-Z0-9 ._-]{3,24}",
        affects_strat,
        "[a-zA-Z0-9 ._-]{3,24}",
        prop::collection::vec(arb_catalog_cap(), 0..=4),
        prop::collection::btree_map("[a-z][a-z0-9_]{0,8}", arb_param_val(), 0..=3),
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
                id: format!("spec-{index}"),
                platform,
                kind,
                divergence,
                summary: format!("summary {summary}"),
                affects_other_platforms,
                other_platform_behavior: format!("fallback {other_platform_behavior}"),
                requires_capabilities,
                params,
            },
        )
}

fn arb_valid_manifest() -> impl Strategy<Value = SpecializationManifest> {
    (arb_equivalence_mode(), 1usize..=5usize).prop_flat_map(|(mode, count)| {
        let entries: Vec<_> = (0..count).map(|idx| arb_valid_entry(idx, mode)).collect();
        entries.prop_map(move |entries| SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: mode,
            entries,
        })
    })
}

fn is_bidi_or_separator(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch,
            '\u{061c}'
                | '\u{200e}'..='\u{200f}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
        )
}

#[derive(Serialize)]
struct TomlWrapper {
    specializations: SpecializationManifest,
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Canonical bytes and SHA-256 digest are invariant under entry order and
    /// `requires_capabilities` order, and manifest summary accessors agree with
    /// the declared entries.
    #[test]
    fn prop_manifest_canonical_bytes_and_digest_order_invariant(
        manifest in arb_valid_manifest(),
    ) {
        let mut reordered = manifest.clone();
        reordered.entries.reverse();
        for entry in &mut reordered.entries {
            entry.requires_capabilities.reverse();
        }

        prop_assert_eq!(manifest.canonical_bytes(), reordered.canonical_bytes());
        prop_assert_eq!(manifest.digest(), reordered.digest());
        prop_assert_eq!(manifest.digest_hex(), reordered.digest_hex());

        let hex = manifest.digest_hex();
        prop_assert_eq!(hex.len(), 64);
        prop_assert!(hex.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        prop_assert_eq!(manifest.entry_count(), manifest.entries.len());
        let expected_max = manifest.entries.iter().map(|e| e.divergence).max();
        prop_assert_eq!(manifest.max_divergence(), expected_max);
        let expected_blocking = manifest
            .entries
            .iter()
            .any(|e| e.divergence == DivergenceSeverity::RulesDivergent);
        prop_assert_eq!(manifest.has_blocking_divergence(), expected_blocking);
    }

    /// `validate_specializations` accepts valid manifests and fails closed on
    /// schema version, portable core, empty entries, whitespace identifiers,
    /// duplicate IDs, unsupported platforms, disallowed capabilities, and
    /// `identical-rules` contradictions.
    #[test]
    fn prop_validate_specializations_fail_closed_boundaries(
        manifest in arb_valid_manifest(),
        bad_version in (0u32..100u32).prop_filter("non-v1", |&v| v != SPECIALIZATION_SCHEMA_VERSION),
        bad_cap in prop_oneof![
            Just("*".to_owned()),
            Just(UNKNOWN_CAP_USAGE_KEY.to_owned()),
            Just("RegistryProbe".to_owned()),
            Just("nonexistent.cap.v99".to_owned()),
        ],
    ) {
        let supported: BTreeSet<String> = manifest
            .entries
            .iter()
            .map(|e| e.platform.clone())
            .collect();
        prop_assert!(validate_specializations(&manifest, None, &PROVIDER_REGISTRY).is_ok());
        prop_assert!(
            validate_specializations(&manifest, Some(&supported), &PROVIDER_REGISTRY).is_ok()
        );

        let mut wrong_ver = manifest.clone();
        wrong_ver.schema_version = bad_version;
        let err = validate_specializations(&wrong_ver, None, &PROVIDER_REGISTRY);
        prop_assert_eq!(err, Err(SpecializationError::UnsupportedSchemaVersion(bad_version)));

        let mut wrong_core = manifest.clone();
        wrong_core.portable_core = "semantic/999".to_owned();
        let err = validate_specializations(&wrong_core, None, &PROVIDER_REGISTRY);
        prop_assert!(matches!(err, Err(SpecializationError::UnsupportedPortableCore(_))));

        let mut empty = manifest.clone();
        empty.entries.clear();
        prop_assert_eq!(
            validate_specializations(&empty, None, &PROVIDER_REGISTRY),
            Err(SpecializationError::EmptyEntries)
        );

        let mut padded_id = manifest.clone();
        padded_id.entries[0].id = format!("{} ", padded_id.entries[0].id);
        let err = validate_specializations(&padded_id, None, &PROVIDER_REGISTRY);
        prop_assert!(matches!(
            err,
            Err(SpecializationError::NonCanonicalField { field: "id", .. })
        ), "expected NonCanonicalField for id");

        let mut padded_plat = manifest.clone();
        padded_plat.entries[0].platform = format!(" {}", padded_plat.entries[0].platform);
        let err = validate_specializations(&padded_plat, None, &PROVIDER_REGISTRY);
        prop_assert!(matches!(
            err,
            Err(SpecializationError::NonCanonicalField { field: "platform", .. })
        ), "expected NonCanonicalField for platform");

        let mut dup = manifest.clone();
        let cloned_first = dup.entries[0].clone();
        dup.entries.push(cloned_first);
        let err = validate_specializations(&dup, None, &PROVIDER_REGISTRY);
        prop_assert!(matches!(err, Err(SpecializationError::DuplicateEntryId(_))));

        let empty_supported: BTreeSet<String> = BTreeSet::new();
        let err = validate_specializations(&manifest, Some(&empty_supported), &PROVIDER_REGISTRY);
        prop_assert!(matches!(err, Err(SpecializationError::UnsupportedPlatform { .. })), "expected UnsupportedPlatform");

        let mut disallowed_cap = manifest.clone();
        disallowed_cap.entries[0].requires_capabilities.push(bad_cap.clone());
        let err = validate_specializations(&disallowed_cap, None, &PROVIDER_REGISTRY);
        match err {
            Err(SpecializationError::UnknownCapability { capability, .. }) => {
                prop_assert_eq!(capability, bad_cap);
            }
            other => prop_assert!(false, "expected UnknownCapability, got {other:?}"),
        }

        let mut contra = manifest;
        contra.default_equivalence = EquivalenceMode::IdenticalRules;
        contra.entries[0].divergence = DivergenceSeverity::RulesDivergent;
        let err = validate_specializations(&contra, None, &PROVIDER_REGISTRY);
        match err {
            Err(e @ SpecializationError::EquivalenceContradiction { .. }) => {
                let rendered = format!("{}", e);
                prop_assert!(!rendered.is_empty());
            }
            other => prop_assert!(false, "expected EquivalenceContradiction, got {other:?}"),
        }
    }

    /// `evaluate_specializations` partitions all entries into `active_here` and
    /// `other_platforms`, aggregates `missing_capabilities` accurately, and is
    /// monotonic under widening `offered_capabilities`.
    #[test]
    fn prop_evaluate_specializations_partition_and_monotonic_offers(
        manifest in arb_valid_manifest(),
        client_platform in arb_known_platform(),
        base_offers in prop::collection::btree_set(arb_catalog_cap(), 0..=6),
        extra_offers in prop::collection::btree_set(arb_catalog_cap(), 0..=6),
    ) {
        let base_pf = evaluate_specializations(&manifest, &client_platform, &base_offers);
        prop_assert_eq!(
            base_pf.active_here.len() + base_pf.other_platforms.len(),
            manifest.entries.len()
        );
        prop_assert_eq!(base_pf.manifest_digest, manifest.digest());

        let expected_missing: BTreeSet<String> = base_pf
            .active_here
            .iter()
            .flat_map(|a| a.missing_capabilities.iter().cloned())
            .collect();
        prop_assert_eq!(&base_pf.missing_capabilities, &expected_missing);
        prop_assert_eq!(
            base_pf.passes(),
            !base_pf.requires_blocking_interstitial && base_pf.missing_capabilities.is_empty()
        );

        // Entries in `active_here` are deterministically sorted by `id`.
        for pair in base_pf.active_here.windows(2) {
            prop_assert!(pair[0].id <= pair[1].id);
        }

        let mut widened = base_offers;
        widened.extend(extra_offers);
        let wide_pf = evaluate_specializations(&manifest, &client_platform, &widened);
        prop_assert!(wide_pf.missing_capabilities.is_subset(&base_pf.missing_capabilities));
        if base_pf.passes() {
            prop_assert!(wide_pf.passes());
        }
    }

    /// `render_parity_card` strips bidi directional overrides and replaces
    /// control / Unicode line-separator characters so untrusted strings cannot
    /// inject extra lines into the pre-flight parity card.
    #[test]
    fn prop_parity_card_sanitizes_control_and_bidi_injection(
        mut manifest in arb_valid_manifest(),
        world_tail in "[a-zA-Z0-9 ]{1,12}",
        summary_tail in "[a-zA-Z0-9 ]{1,12}",
        behavior_tail in "[a-zA-Z0-9 ]{1,12}",
    ) {
        let injected_world = format!("world\n\r\u{2028}\u{202e}\u{2066}{world_tail}");
        manifest.entries[0].summary = format!("sum\n\t\u{2029}\u{200f}{summary_tail}");
        manifest.entries[0].other_platform_behavior =
            format!("beh\r\n\u{061c}\u{202d}{behavior_tail}");

        let client = manifest.entries[0].platform.clone();
        let offered = BTreeSet::new();
        let pf = evaluate_specializations(&manifest, &client, &offered);
        let card = pf.render_parity_card(&injected_world);

        let lines: Vec<&str> = card.lines().collect();
        let missing_lines = pf
            .active_here
            .iter()
            .filter(|a| !a.missing_capabilities.is_empty())
            .count();
        let expected_lines = 1
            + usize::from(pf.requires_blocking_interstitial)
            + pf.active_here.len()
            + missing_lines
            + pf.other_platforms.len();
        prop_assert_eq!(lines.len(), expected_lines);

        for line in lines {
            prop_assert!(!line.chars().any(is_bidi_or_separator));
        }
    }

    /// `detect_parity_drift` reports zero drift on identical snapshots and
    /// blocks on platform mismatch, epoch regression, and same-epoch
    /// declaration equivocation.
    #[test]
    fn prop_detect_parity_drift_identity_and_epoch_invariants(
        manifest in arb_valid_manifest(),
        surface in arb_builtin_surface(),
        other_surface in arb_builtin_surface(),
        epoch in 2u64..=10_000u64,
        issued_at in 1u64..=1_000_000u64,
    ) {
        let id = default_surface_identity(surface);
        let decl = surface.declaration(id, epoch, issued_at);
        let base_snap = PlatformParitySnapshot::capture(&manifest, &decl);

        // Reflexivity: identical snapshot -> zero drift.
        let same_report = detect_parity_drift(&base_snap, &base_snap);
        prop_assert!(!same_report.has_drift());
        prop_assert!(!same_report.has_regressions());
        prop_assert!(!same_report.requires_blocking_action());
        prop_assert_eq!(same_report.highest_severity, ParityDriftSeverity::None);

        // Epoch regression -> Blocking.
        let older_decl = surface.declaration(id, epoch - 1, issued_at);
        let older_snap = PlatformParitySnapshot::capture(&manifest, &older_decl);
        let reg_report = detect_parity_drift(&base_snap, &older_snap);
        prop_assert!(reg_report.requires_blocking_action());
        prop_assert!(reg_report.findings.iter().any(|f| matches!(
            f,
            ParityDriftFinding::EpochRegression {
                baseline_epoch,
                candidate_epoch,
            } if *baseline_epoch == epoch && *candidate_epoch == epoch - 1
        )), "expected EpochRegression finding");

        // Same-epoch equivocation (different issued_at => different digest).
        let equiv_decl = surface.declaration(id, epoch, issued_at + 1);
        let equiv_snap = PlatformParitySnapshot::capture(&manifest, &equiv_decl);
        let equiv_report = detect_parity_drift(&base_snap, &equiv_snap);
        prop_assert!(equiv_report.requires_blocking_action());
        prop_assert!(equiv_report.findings.iter().any(|f| matches!(
            f,
            ParityDriftFinding::SameEpochDeclarationEquivocation { epoch: e, .. } if *e == epoch
        )), "expected SameEpochDeclarationEquivocation finding");

        // Distinct platforms -> PlatformMismatch (Blocking).
        if surface != other_surface {
            let other_id = default_surface_identity(other_surface);
            let other_decl = other_surface.declaration(other_id, epoch + 1, issued_at);
            let other_snap = PlatformParitySnapshot::capture(&manifest, &other_decl);
            let mm_report = detect_parity_drift(&base_snap, &other_snap);
            prop_assert!(mm_report.requires_blocking_action());
            prop_assert!(mm_report.findings.iter().any(|f| matches!(
                f,
                ParityDriftFinding::PlatformMismatch { .. }
            )), "expected PlatformMismatch finding");
        }
    }

    /// Dropping an active required capability across an epoch upgrade raises a
    /// blocking `ActiveCapabilityDropped` finding when baseline passed, and
    /// restoring it raises an informational `ActiveCapabilityRestored` finding.
    #[test]
    fn prop_detect_upgrade_parity_drift_capability_drop_and_restore(
        surface in arb_builtin_surface(),
        epoch in 1u64..=10_000u64,
        issued_at in 1u64..=1_000_000u64,
    ) {
        let id = default_surface_identity(surface);
        let full_decl = surface.declaration(id, epoch, issued_at);
        let req_cap = full_decl.offered_capabilities[0].clone();

        let manifest = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![SpecializationEntry {
                id: "cap-guard".to_owned(),
                platform: full_decl.platform.clone(),
                kind: SpecializationKind::RawHtml,
                divergence: DivergenceSeverity::CosmeticOnly,
                summary: "requires base cap".to_owned(),
                affects_other_platforms: false,
                other_platform_behavior: "standard rendering".to_owned(),
                requires_capabilities: vec![req_cap.clone()],
                params: BTreeMap::new(),
            }],
        };

        let mut degraded_decl = surface.declaration(id, epoch + 1, issued_at + 10);
        degraded_decl.offered_capabilities.retain(|c| c != &req_cap);

        let drop_report =
            detect_upgrade_parity_drift(&manifest, &full_decl, &manifest, &degraded_decl);
        prop_assert!(drop_report.requires_blocking_action());
        prop_assert!(drop_report.has_regressions());
        prop_assert!(drop_report.findings.iter().any(|f| matches!(
            f,
            ParityDriftFinding::ActiveCapabilityDropped {
                entry_id,
                dropped_capabilities,
                broke_passing_preflight: true,
            } if entry_id == "cap-guard" && dropped_capabilities.contains(&req_cap)
        )), "expected ActiveCapabilityDropped finding");

        let restored_decl = surface.declaration(id, epoch + 2, issued_at + 20);
        let restore_report =
            detect_upgrade_parity_drift(&manifest, &degraded_decl, &manifest, &restored_decl);
        prop_assert!(!restore_report.has_regressions());
        prop_assert_eq!(restore_report.highest_severity, ParityDriftSeverity::Informational);
        prop_assert!(restore_report.findings.iter().any(|f| matches!(
            f,
            ParityDriftFinding::ActiveCapabilityRestored {
                entry_id,
                restored_capabilities,
            } if entry_id == "cap-guard" && restored_capabilities.contains(&req_cap)
        )), "expected ActiveCapabilityRestored finding");
    }

    /// Escalating or reducing a specialization's divergence severity across an
    /// epoch upgrade produces the matching drift finding and respects single-line
    /// summary rendering.
    #[test]
    fn prop_detect_parity_drift_severity_escalation_and_reduction(
        before in arb_divergence_severity(),
        after in arb_divergence_severity(),
        surface in arb_builtin_surface(),
        epoch in 1u64..=10_000u64,
    ) {
        prop_assume!(before != after);

        let id = default_surface_identity(surface);
        let base_decl = surface.declaration(id, epoch, 100);
        let cand_decl = surface.declaration(id, epoch + 1, 200);

        let make_manifest = |div: DivergenceSeverity| SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::PlatformDivergent,
            entries: vec![SpecializationEntry {
                id: "sev-test".to_owned(),
                platform: base_decl.platform.clone(),
                kind: SpecializationKind::KittyGraphics,
                divergence: div,
                summary: "severity transition".to_owned(),
                affects_other_platforms: false,
                other_platform_behavior: "text fallback".to_owned(),
                requires_capabilities: Vec::new(),
                params: BTreeMap::new(),
            }],
        };

        let base_manifest = make_manifest(before);
        let cand_manifest = make_manifest(after);
        let report =
            detect_upgrade_parity_drift(&base_manifest, &base_decl, &cand_manifest, &cand_decl);

        if after > before {
            prop_assert!(report.findings.iter().any(|f| matches!(
                f,
                ParityDriftFinding::DivergenceSeverityEscalated {
                    entry_id,
                    before: b,
                    after: a,
                } if entry_id == "sev-test" && *b == before && *a == after
            )), "expected DivergenceSeverityEscalated finding");
            if after == DivergenceSeverity::RulesDivergent {
                prop_assert!(report.requires_blocking_action());
                prop_assert!(report.findings.contains(&ParityDriftFinding::BlockingInterstitialIntroduced));
            }
        } else {
            prop_assert!(report.findings.iter().any(|f| matches!(
                f,
                ParityDriftFinding::DivergenceSeverityReduced {
                    entry_id,
                    before: b,
                    after: a,
                } if entry_id == "sev-test" && *b == before && *a == after
            )), "expected DivergenceSeverityReduced finding");
        }

        let summary = report.render_summary();
        let summary_lines: Vec<&str> = summary.lines().collect();
        prop_assert_eq!(summary_lines.len(), 1 + report.findings.len());
        for line in summary_lines {
            prop_assert!(!line.chars().any(is_bidi_or_separator));
        }
    }

    /// `BuiltinSurface` parse/name round-trips, `platform_aliases_match`
    /// reflexivity and symmetry, transport alias separation (`roc-ssh` vs
    /// `roc-telnet`), and deterministic distinct default Ed25519 identities.
    #[test]
    fn prop_builtin_surface_roundtrip_and_alias_symmetry(
        surface in arb_builtin_surface(),
        lhs in prop_oneof![arb_known_platform(), "[a-z_-]{1,16}"],
        rhs in prop_oneof![arb_known_platform(), "[a-z_-]{1,16}"],
    ) {
        prop_assert_eq!(BuiltinSurface::parse(surface.canonical_name()), Some(surface));
        prop_assert_eq!(BuiltinSurface::parse(surface.app_manifest_alias()), Some(surface));
        prop_assert!(platform_aliases_match(
            surface.canonical_name(),
            surface.app_manifest_alias()
        ));
        prop_assert!(platform_aliases_match(
            surface.app_manifest_alias(),
            surface.canonical_name()
        ));

        // Reflexivity and symmetry for arbitrary pairs.
        prop_assert!(platform_aliases_match(&lhs, &lhs));
        prop_assert_eq!(
            platform_aliases_match(&lhs, &rhs),
            platform_aliases_match(&rhs, &lhs)
        );

        // CLI transport aliases bridge to `cli_terminal` without conflating each other.
        prop_assert!(platform_aliases_match("cli_terminal", "roc-ssh"));
        prop_assert!(platform_aliases_match("cli_terminal", "roc-telnet"));
        prop_assert!(!platform_aliases_match("roc-ssh", "roc-telnet"));

        // Deterministic, pairwise-distinct default identities across all 6 surfaces.
        let id1 = default_surface_identity(surface);
        let id2 = default_surface_identity(surface);
        prop_assert_eq!(id1, id2);

        let all_ids: BTreeSet<[u8; 32]> = BuiltinSurface::ALL
            .iter()
            .map(|s| default_surface_identity(*s).0)
            .collect();
        prop_assert_eq!(all_ids.len(), BuiltinSurface::ALL.len());
    }

    /// All 6 built-in surface declarations validate, use only catalog-registered
    /// capabilities, pass the core conformance kit with zero failures, and
    /// preserve `L1Pure` exclusions on `Gemini` and `Gopher`.
    #[test]
    fn prop_all_builtin_surfaces_validate_and_pass_conformance(
        epoch in 1u64..=100_000u64,
        issued_at in 0u64..=1_000_000u64,
    ) {
        let identity = default_surface_identity(BuiltinSurface::WorldSession);
        let decls = all_builtin_surface_declarations(identity, epoch, issued_at);
        prop_assert_eq!(decls.len(), BuiltinSurface::ALL.len());

        for (surface, decl) in BuiltinSurface::ALL.iter().zip(decls.iter()) {
            prop_assert!(validate_platform_declaration(decl, None).is_ok());
            prop_assert!(validate_platform_declaration(decl, Some(epoch - 1)).is_ok());
            prop_assert_eq!(BuiltinSurface::parse(&decl.platform), Some(*surface));
            prop_assert!(platform_aliases_match(surface.canonical_name(), &decl.platform));

            for cap in &decl.offered_capabilities {
                prop_assert!(PROVIDER_REGISTRY.get(cap).is_some());
            }

            if matches!(surface, BuiltinSurface::Gemini | BuiltinSurface::Gopher) {
                for forbidden in ["embed.slot", "http.fetch", "fs.sandbox.read", "fs.sandbox.write"]
                {
                    prop_assert!(!decl.offered_capabilities.iter().any(|c| c == forbidden));
                }
            }
        }

        let reports =
            verify_all_builtin_surfaces_conformance(identity, epoch, issued_at, &PROVIDER_REGISTRY);
        prop_assert_eq!(reports.len(), BuiltinSurface::ALL.len());
        for report in reports {
            prop_assert!(report.all_passed());
            prop_assert_eq!(report.failed, 0);
        }
    }

    /// Valid manifests round-trip losslessly through TOML serialization and
    /// `parse_specializations_toml`, while unknown top-level fields fail closed.
    #[test]
    fn prop_specializations_toml_roundtrip_and_deny_unknown_fields(
        manifest in arb_valid_manifest(),
    ) {
        let wrapped = TomlWrapper {
            specializations: manifest.clone(),
        };
        let Ok(encoded) = toml::to_string(&wrapped) else {
            return Err(TestCaseError::fail("failed to serialize manifest to TOML"));
        };
        let Ok(decoded) = parse_specializations_toml(&encoded) else {
            return Err(TestCaseError::fail("failed to parse serialized manifest TOML"));
        };
        prop_assert_eq!(&decoded, &manifest);
        prop_assert_eq!(decoded.digest(), manifest.digest());

        let with_unknown = encoded.replace(
            "[specializations]\n",
            "[specializations]\nunknown_extra_flag = true\n",
        );
        let rejected = parse_specializations_toml(&with_unknown);
        prop_assert!(matches!(rejected, Err(SpecializationError::TomlParse(_))));
    }
}
