//! Property-based integration tests for `id_caps::specialization`.
//!
//! Run tag: `123614z` (`Gemini`, `2027-01-01T12:36:14Z` / `2027-01-01T06:36:14-06:00`).

use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, SPECIALIZATION_SCHEMA_VERSION,
    SpecializationEntry, SpecializationKind, SpecializationManifest,
};
use proptest::prelude::*;
use std::collections::BTreeMap;

fn valid_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,19}".prop_map(String::from)
}

fn any_mode() -> impl Strategy<Value = EquivalenceMode> {
    prop_oneof![
        Just(EquivalenceMode::IdenticalRules),
        Just(EquivalenceMode::PlatformDivergent),
    ]
}

fn any_kind() -> impl Strategy<Value = SpecializationKind> {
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

fn any_severity() -> impl Strategy<Value = DivergenceSeverity> {
    prop_oneof![
        Just(DivergenceSeverity::CosmeticOnly),
        Just(DivergenceSeverity::ErgonomicEnhanced),
        Just(DivergenceSeverity::FeatureExtended),
        Just(DivergenceSeverity::RulesDivergent),
    ]
}

fn any_entry() -> impl Strategy<Value = SpecializationEntry> {
    (
        valid_id(),
        valid_id(),
        any_kind(),
        any_severity(),
        "[a-zA-Z0-9 _.-]{1,32}".prop_map(String::from),
        any::<bool>(),
        "[a-zA-Z0-9 _.-]{1,32}".prop_map(String::from),
    )
        .prop_map(
            |(
                id,
                platform,
                kind,
                divergence,
                summary,
                affects_other_platforms,
                other_platform_behavior,
            )| {
                SpecializationEntry {
                    id,
                    platform,
                    kind,
                    divergence,
                    summary,
                    affects_other_platforms,
                    other_platform_behavior,
                    requires_capabilities: Vec::new(),
                    params: BTreeMap::new(),
                }
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn equivalence_mode_flags_partition_and_wire_names_roundtrip(mode in any_mode()) {
        prop_assert_ne!(mode.is_identical_rules(), mode.is_platform_divergent());
        prop_assert!(!mode.wire_name().is_empty());
        let json = serde_json::to_string(&mode)
            .map_err(|e| TestCaseError::fail(format!("serialize failed: {e}")))?;
        let decoded: EquivalenceMode = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(format!("deserialize failed: {e}")))?;
        prop_assert_eq!(decoded, mode);
    }

    #[test]
    fn specialization_kind_wire_name_non_empty_and_serde_roundtrips(kind in any_kind()) {
        prop_assert!(!kind.wire_name().is_empty());
        let json = serde_json::to_string(&kind)
            .map_err(|e| TestCaseError::fail(format!("serialize failed: {e}")))?;
        let decoded: SpecializationKind = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(format!("deserialize failed: {e}")))?;
        prop_assert_eq!(decoded, kind);
    }

    #[test]
    fn divergence_severity_ordinal_matches_ord_and_interstitial(
        a in any_severity(),
        b in any_severity(),
    ) {
        prop_assert_eq!(a.ordinal() <= b.ordinal(), a <= b);
        prop_assert_eq!(a.requires_blocking_interstitial(), a.is_rules_divergent());
        prop_assert_eq!(a.is_cosmetic(), a.ordinal() == 0);
        prop_assert_eq!(a.is_rules_divergent(), a.ordinal() == 3);
        prop_assert!(!a.wire_name().is_empty());
    }

    #[test]
    fn manifest_canonical_bytes_and_digest_are_order_independent(
        mode in any_mode(),
        entries in prop::collection::vec(any_entry(), 0..6),
    ) {
        let mut reversed = entries.clone();
        reversed.reverse();
        let m1 = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: String::from(PORTABLE_CORE_SEMANTIC_V1),
            default_equivalence: mode,
            entries,
        };
        let m2 = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: String::from(PORTABLE_CORE_SEMANTIC_V1),
            default_equivalence: mode,
            entries: reversed,
        };
        prop_assert_eq!(m1.canonical_bytes(), m2.canonical_bytes());
        prop_assert_eq!(m1.digest(), m2.digest());
        prop_assert_eq!(m1.digest_hex(), m2.digest_hex());
        prop_assert_eq!(m1.digest_hex().len(), 64);
        prop_assert_eq!(m1.entry_count(), m2.entry_count());
        prop_assert_eq!(m1.max_divergence(), m2.max_divergence());
        prop_assert_eq!(m1.has_blocking_divergence(), m2.has_blocking_divergence());
    }

    #[test]
    fn entry_platform_filter_matches_targets_platform(
        entries in prop::collection::vec(any_entry(), 0..6),
        probe in valid_id(),
    ) {
        let manifest = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: String::from(PORTABLE_CORE_SEMANTIC_V1),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries,
        };
        let filtered = manifest.entries_for_platform(&probe);
        for entry in &filtered {
            prop_assert!(entry.targets_platform(&probe));
        }
        let expected_count = manifest.entries.iter().filter(|e| e.targets_platform(&probe)).count();
        prop_assert_eq!(filtered.len(), expected_count);
    }

    #[test]
    fn manifest_roundtrips_serde_json(
        mode in any_mode(),
        entries in prop::collection::vec(any_entry(), 0..4),
    ) {
        let manifest = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: String::from(PORTABLE_CORE_SEMANTIC_V1),
            default_equivalence: mode,
            entries,
        };
        let json = serde_json::to_string(&manifest)
            .map_err(|e| TestCaseError::fail(format!("serialize failed: {e}")))?;
        let decoded: SpecializationManifest = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(format!("deserialize failed: {e}")))?;
        prop_assert_eq!(decoded, manifest);
    }
}
