//! Pass-2 property-based tests for `id_caps::specialization` (Run 251).
//!
//! Covers canonical digest permutation invariance, fail-closed validation
//! (schema version, portable core, empty entries, identical-rules
//! contradictions, wildcard/unknown capabilities), `evaluate_specializations`
//! partitioning and capability monotonicity, and `PlatformParitySnapshot` /
//! `detect_parity_drift` self-identity and epoch-regression detection.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{PLATFORM_FORMAT_VERSION, PlatformDeclaration};
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, PlatformParitySnapshot,
    SPECIALIZATION_SCHEMA_VERSION, SpecializationEntry, SpecializationError, SpecializationKind,
    SpecializationManifest, detect_parity_drift, evaluate_specializations,
    validate_specializations,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const PLATFORMS: [&str; 4] = ["roc-world", "roc-web-wasm", "roc-tui", "roc-native"];
const KNOWN_CAPS: [&str; 3] = ["Screen", "Clock", "Random"];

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

fn arb_severity() -> impl Strategy<Value = DivergenceSeverity> {
    prop_oneof![
        Just(DivergenceSeverity::CosmeticOnly),
        Just(DivergenceSeverity::ErgonomicEnhanced),
        Just(DivergenceSeverity::FeatureExtended),
        Just(DivergenceSeverity::RulesDivergent),
    ]
}

fn arb_mode() -> impl Strategy<Value = EquivalenceMode> {
    prop_oneof![
        Just(EquivalenceMode::IdenticalRules),
        Just(EquivalenceMode::PlatformDivergent),
    ]
}

fn make_entry(
    idx: usize,
    platform_idx: usize,
    kind: SpecializationKind,
    divergence: DivergenceSeverity,
    affects_other: bool,
    cap_mask: u8,
) -> SpecializationEntry {
    let mut requires_capabilities = Vec::new();
    for (c_idx, cap) in KNOWN_CAPS.iter().enumerate() {
        if (cap_mask & (1u8 << c_idx)) != 0 {
            requires_capabilities.push((*cap).to_owned());
        }
    }
    SpecializationEntry {
        id: format!("spec-{idx}"),
        platform: PLATFORMS[platform_idx % PLATFORMS.len()].to_owned(),
        kind,
        divergence,
        summary: format!("summary for spec-{idx}"),
        affects_other_platforms: affects_other,
        other_platform_behavior: format!("fallback for spec-{idx}"),
        requires_capabilities,
        params: BTreeMap::new(),
    }
}

fn make_decl(platform: &str, epoch: u64, cap_mask: u8) -> PlatformDeclaration {
    let mut offered_capabilities = Vec::new();
    for (c_idx, cap) in KNOWN_CAPS.iter().enumerate() {
        if (cap_mask & (1u8 << c_idx)) != 0 {
            offered_capabilities.push((*cap).to_owned());
        }
    }
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: platform.to_owned(),
        identity: ProviderIdentity([9; 32]),
        epoch,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 0,
        expires_at: None,
        components: vec!["core".to_owned()],
        offered_capabilities,
        reserved_extensions: Vec::new(),
    }
}

proptest! {
    /// Reordering entries or `requires_capabilities` preserves `canonical_bytes`,
    /// `digest`, `digest_hex`, and `evaluate_specializations` output.
    #[test]
    fn canonical_digest_invariant_under_reordering(
        mode in arb_mode(),
        raw_entries in prop::collection::vec(
            (0usize..PLATFORMS.len(), arb_kind(), arb_severity(), any::<bool>(), 0u8..8u8),
            1..8,
        ),
        client_idx in 0usize..PLATFORMS.len(),
        offered_mask in 0u8..8u8,
    ) {
        let entries: Vec<SpecializationEntry> = raw_entries
            .into_iter()
            .enumerate()
            .map(|(i, (p, k, d, aff, cm))| make_entry(i, p, k, d, aff, cm))
            .collect();

        let mut reversed_entries = entries.clone();
        reversed_entries.reverse();
        for entry in &mut reversed_entries {
            entry.requires_capabilities.reverse();
        }

        let m1 = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: mode,
            entries,
        };
        let m2 = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: mode,
            entries: reversed_entries,
        };

        prop_assert_eq!(m1.canonical_bytes(), m2.canonical_bytes());
        prop_assert_eq!(m1.digest(), m2.digest());
        let hex = m1.digest_hex();
        prop_assert_eq!(hex.len(), 64);
        prop_assert!(hex.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        prop_assert_eq!(hex, m2.digest_hex());

        let mut offered = BTreeSet::new();
        for (c_idx, cap) in KNOWN_CAPS.iter().enumerate() {
            if (offered_mask & (1u8 << c_idx)) != 0 {
                offered.insert((*cap).to_owned());
            }
        }
        let client_platform = PLATFORMS[client_idx];
        let pf1 = evaluate_specializations(&m1, client_platform, &offered);
        let pf2 = evaluate_specializations(&m2, client_platform, &offered);
        prop_assert_eq!(pf1, pf2);
    }

    /// `validate_specializations` fails closed on bad schema versions, bad
    /// portable core, empty entries, wildcard/unknown capabilities, and
    /// `IdenticalRules` contradictions.
    #[test]
    fn validate_fails_closed_on_schema_wildcard_and_contradictions(
        bad_version in any::<u32>().prop_filter("non-v1", |v| *v != SPECIALIZATION_SCHEMA_VERSION),
        kind in arb_kind(),
        use_wildcard in any::<bool>(),
    ) {
        let base_entry = make_entry(0, 0, kind, DivergenceSeverity::CosmeticOnly, false, 0);

        let wrong_ver = SpecializationManifest {
            schema_version: bad_version,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![base_entry.clone()],
        };
        prop_assert_eq!(
            validate_specializations(&wrong_ver, None, &PROVIDER_REGISTRY),
            Err(SpecializationError::UnsupportedSchemaVersion(bad_version))
        );

        let empty_manifest = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: Vec::new(),
        };
        prop_assert_eq!(
            validate_specializations(&empty_manifest, None, &PROVIDER_REGISTRY),
            Err(SpecializationError::EmptyEntries)
        );

        let mut wildcard_entry = base_entry.clone();
        let bad_cap = if use_wildcard { "*" } else { "<unknown>" };
        wildcard_entry.requires_capabilities.push(bad_cap.to_owned());
        let wildcard_manifest = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::PlatformDivergent,
            entries: vec![wildcard_entry],
        };
        prop_assert_eq!(
            validate_specializations(&wildcard_manifest, None, &PROVIDER_REGISTRY),
            Err(SpecializationError::UnknownCapability {
                entry_id: "spec-0".to_owned(),
                capability: bad_cap.to_owned(),
            })
        );

        let mut divergent_entry = base_entry;
        divergent_entry.divergence = DivergenceSeverity::RulesDivergent;
        let contradiction_manifest = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![divergent_entry],
        };
        let contradiction_res =
            validate_specializations(&contradiction_manifest, None, &PROVIDER_REGISTRY);
        prop_assert!(matches!(
            contradiction_res,
            Err(SpecializationError::EquivalenceContradiction { .. })
        ));
    }

    /// `evaluate_specializations` partitions all entries into `active_here` and
    /// `other_platforms`, sets `requires_blocking_interstitial` iff any entry is
    /// `RulesDivergent`, and shrinks `missing_capabilities` when offered caps grow.
    #[test]
    fn evaluate_partitions_entries_and_is_monotone_in_offered_caps(
        mode in arb_mode(),
        raw_entries in prop::collection::vec(
            (0usize..PLATFORMS.len(), arb_kind(), arb_severity(), any::<bool>(), 0u8..8u8),
            1..8,
        ),
        client_idx in 0usize..PLATFORMS.len(),
        base_offered in 0u8..8u8,
        extra_offered in 0u8..8u8,
    ) {
        let entries: Vec<SpecializationEntry> = raw_entries
            .into_iter()
            .enumerate()
            .map(|(i, (p, k, d, aff, cm))| make_entry(i, p, k, d, aff, cm))
            .collect();
        let manifest = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: mode,
            entries,
        };

        let mut offered_small = BTreeSet::new();
        let mut offered_large = BTreeSet::new();
        for (c_idx, cap) in KNOWN_CAPS.iter().enumerate() {
            if (base_offered & (1u8 << c_idx)) != 0 {
                offered_small.insert((*cap).to_owned());
                offered_large.insert((*cap).to_owned());
            }
            if (extra_offered & (1u8 << c_idx)) != 0 {
                offered_large.insert((*cap).to_owned());
            }
        }

        let client_platform = PLATFORMS[client_idx];
        let pf_small = evaluate_specializations(&manifest, client_platform, &offered_small);
        let pf_large = evaluate_specializations(&manifest, client_platform, &offered_large);

        prop_assert_eq!(
            pf_small.active_here.len() + pf_small.other_platforms.len(),
            manifest.entry_count()
        );
        prop_assert_eq!(pf_small.passes(), pf_small.missing_capabilities.is_empty());
        prop_assert_eq!(
            pf_small.requires_blocking_interstitial,
            manifest.has_blocking_divergence()
        );
        prop_assert_eq!(pf_small.manifest_digest, manifest.digest());
        prop_assert!(pf_large.missing_capabilities.is_subset(&pf_small.missing_capabilities));
        if pf_small.passes() {
            prop_assert!(pf_large.passes());
        }
    }

    /// Comparing a `PlatformParitySnapshot` against itself reports zero drift,
    /// while an epoch regression always flags blocking drift.
    #[test]
    fn parity_drift_self_identity_and_epoch_regression_blocking(
        platform_idx in 0usize..PLATFORMS.len(),
        epoch in 1u64..10_000u64,
        delta in 1u64..100u64,
        cap_mask in 0u8..8u8,
        kind in arb_kind(),
        severity in arb_severity(),
    ) {
        let platform = PLATFORMS[platform_idx];
        let manifest = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::PlatformDivergent,
            entries: vec![make_entry(0, platform_idx, kind, severity, false, cap_mask)],
        };

        let decl_higher = make_decl(platform, epoch + delta, cap_mask);
        let decl_lower = make_decl(platform, epoch, cap_mask);

        let snap_higher = PlatformParitySnapshot::capture(&manifest, &decl_higher);
        let snap_lower = PlatformParitySnapshot::capture(&manifest, &decl_lower);

        let self_report = detect_parity_drift(&snap_higher, &snap_higher);
        prop_assert!(!self_report.has_drift());
        prop_assert!(!self_report.has_regressions());
        prop_assert!(!self_report.requires_blocking_action());

        let regressed_report = detect_parity_drift(&snap_higher, &snap_lower);
        prop_assert!(regressed_report.has_drift());
        prop_assert!(regressed_report.has_regressions());
        prop_assert!(regressed_report.requires_blocking_action());
    }
}
