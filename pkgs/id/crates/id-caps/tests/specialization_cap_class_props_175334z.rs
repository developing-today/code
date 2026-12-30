//! Property-based tests for `id_caps::specialization` and `id_caps::cap_class`.
//!
//! Producer run: 2026-12-30T17:53:34Z (2026-12-30T11:53:34-06:00)
//! Seed: Gemini|2026-12-30T17:53:34Z|2026-12-30T11:53:34-06:00
//! Refs #4403, Refs #25105

use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_NONE, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class,
    is_known_cap_class, resolve_cap_class,
};
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, SPECIALIZATION_SCHEMA_VERSION,
    SpecializationKind,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const ALL_KINDS: [SpecializationKind; 11] = [
    SpecializationKind::RawHtml,
    SpecializationKind::RawCss,
    SpecializationKind::RawHttpHeaders,
    SpecializationKind::HttpCookies,
    SpecializationKind::HttpSseStream,
    SpecializationKind::KittyGraphics,
    SpecializationKind::KittyKeyboard,
    SpecializationKind::TerminalKeybindings,
    SpecializationKind::GeminiClientCert,
    SpecializationKind::LocalFsAccess,
    SpecializationKind::NativeEngineHook,
];

const ALL_SEVERITIES: [DivergenceSeverity; 4] = [
    DivergenceSeverity::CosmeticOnly,
    DivergenceSeverity::ErgonomicEnhanced,
    DivergenceSeverity::FeatureExtended,
    DivergenceSeverity::RulesDivergent,
];

proptest! {
    #[test]
    fn equivalence_mode_predicates_and_serde_roundtrip(identical in any::<bool>()) {
        prop_assert_eq!(SPECIALIZATION_SCHEMA_VERSION, 1);
        prop_assert_eq!(PORTABLE_CORE_SEMANTIC_V1, "semantic/1");

        let mode = if identical {
            EquivalenceMode::IdenticalRules
        } else {
            EquivalenceMode::PlatformDivergent
        };
        prop_assert_eq!(mode.is_identical_rules(), identical);
        prop_assert_eq!(mode.is_platform_divergent(), !identical);
        prop_assert_eq!(
            mode.wire_name(),
            if identical {
                "identical-rules"
            } else {
                "platform-divergent"
            }
        );

        let encoded = serde_json::to_string(&mode);
        prop_assert!(encoded.is_ok());
        if let Ok(json_str) = encoded {
            let decoded: Result<EquivalenceMode, _> = serde_json::from_str(&json_str);
            prop_assert_eq!(decoded.ok(), Some(mode));
        }
    }

    #[test]
    fn specialization_kind_and_severity_wire_names_and_ordering(
        k_idx in 0usize..11usize,
        s_a in 0usize..4usize,
        s_b in 0usize..4usize,
    ) {
        let kind = ALL_KINDS[k_idx];
        prop_assert!(!kind.wire_name().is_empty());
        let kind_json = serde_json::to_string(&kind);
        prop_assert!(kind_json.is_ok());
        if let Ok(s) = kind_json {
            let decoded: Result<SpecializationKind, _> = serde_json::from_str(&s);
            prop_assert_eq!(decoded.ok(), Some(kind));
        }

        let sev_a = ALL_SEVERITIES[s_a];
        let sev_b = ALL_SEVERITIES[s_b];
        prop_assert_eq!(sev_a.ordinal() as usize, s_a);
        prop_assert_eq!(sev_a.ordinal().cmp(&sev_b.ordinal()), s_a.cmp(&s_b));
        prop_assert!(!sev_a.wire_name().is_empty());
    }

    #[test]
    fn cap_class_table_lookup_and_unknown_fallback(
        idx in 0usize..CAP_CLASSES.len(),
        bogus in "bogus\\.[a-z]{3,12}",
    ) {
        prop_assert_eq!(CAP_CLASS_TABLE_VERSION, 3);
        let entry = &CAP_CLASSES[idx];
        prop_assert!(is_known_cap_class(entry.id));
        prop_assert_eq!(cap_class(entry.id), Some(entry));
        prop_assert_eq!(resolve_cap_class(entry.id), entry);
        prop_assert_eq!(entry.disclosing(), entry.message.is_some());
        prop_assert_eq!(entry.is_none(), entry.id == CLASS_NONE);
        prop_assert_eq!(entry.is_unknown(), entry.id == CLASS_UNKNOWN);

        prop_assert!(!is_known_cap_class(&bogus));
        prop_assert_eq!(cap_class(&bogus), None);
        let fallback = resolve_cap_class(&bogus);
        prop_assert_eq!(fallback, &UNKNOWN_CAP_CLASS);
        prop_assert!(fallback.is_unknown());
        prop_assert!(fallback.disclosing());
        prop_assert_eq!(PROVIDER_REGISTRY.class_for_name(&bogus), &UNKNOWN_CAP_CLASS);
    }

    #[test]
    fn provider_registry_entries_resolve_to_known_cap_classes(
        idx in 0usize..PROVIDER_REGISTRY.entries().len(),
    ) {
        let manifest = &PROVIDER_REGISTRY.entries()[idx];
        let resolved = PROVIDER_REGISTRY.class_for_name(manifest.name);
        prop_assert_eq!(resolved, manifest.cap_class());
        prop_assert!(!resolved.id.is_empty());
    }
}
