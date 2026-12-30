//! Cross-module property-based tests for `preflight`, `preflight_text`, and `specialization`.
//!
//! Covers:
//! - Three-way `preflight` compatibility invariants (`DeclaredSide`, `ScannedSide`, `OfferedSide`),
//!   blocking vs advisory `DisagreementKind` semantics, fail-closed `ScanUncertified`, and
//!   monotonicity under offering additional capabilities/components.
//! - `preflight_text::render_compatibility` header alignment with `PreflightReport::passes()` and
//!   deterministic ordering of blocking lines before advisory lines.
//! - `specialization` manifest canonical digest determinism (permutation invariance across entry
//!   order and `requires_capabilities` order), `validate_specializations` fail-closed rules, and
//!   `evaluate_specializations` / `render_parity_card` invariants.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::preflight::{DeclaredSide, DisagreementKind, OfferedSide, ScannedSide, preflight};
use id_caps::preflight_text::render_compatibility;
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, SPECIALIZATION_SCHEMA_VERSION,
    SpecializationEntry, SpecializationError, SpecializationKind, SpecializationManifest,
    evaluate_specializations, validate_specializations,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const SAMPLE_CAPS: &[&str] = &["time.now", "chat.say", "players", "kv.get", "kv.set"];
const SAMPLE_COMPONENTS: &[&str] = &["gateway", "renderer", "audio", "storage"];

fn arb_cap_set() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(0usize..SAMPLE_CAPS.len(), 0..=SAMPLE_CAPS.len()).prop_map(|idxs| {
        idxs.into_iter()
            .map(|i| SAMPLE_CAPS[i].to_owned())
            .collect()
    })
}

fn arb_component_set() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(0usize..SAMPLE_COMPONENTS.len(), 0..=SAMPLE_COMPONENTS.len())
        .prop_map(|idxs| {
            idxs.into_iter()
                .map(|i| SAMPLE_COMPONENTS[i].to_owned())
                .collect()
        })
}

fn arb_severity() -> impl Strategy<Value = DivergenceSeverity> {
    prop_oneof![
        Just(DivergenceSeverity::CosmeticOnly),
        Just(DivergenceSeverity::ErgonomicEnhanced),
        Just(DivergenceSeverity::FeatureExtended),
        Just(DivergenceSeverity::RulesDivergent),
    ]
}

fn arb_spec_kind() -> impl Strategy<Value = SpecializationKind> {
    prop_oneof![
        Just(SpecializationKind::RawHtml),
        Just(SpecializationKind::RawCss),
        Just(SpecializationKind::KittyGraphics),
        Just(SpecializationKind::TerminalKeybindings),
        Just(SpecializationKind::NativeEngineHook),
    ]
}

proptest! {
    #[test]
    fn preflight_pass_gate_and_render_compatibility_agree(
        declared_caps in arb_cap_set(),
        scanned_caps in arb_cap_set(),
        offered_caps in arb_cap_set(),
        declared_components in arb_component_set(),
        offered_components in arb_component_set(),
        certified in any::<bool>(),
    ) {
        let declared = DeclaredSide {
            capabilities: declared_caps.clone(),
            components: declared_components.clone(),
        };
        let scanned = ScannedSide {
            capabilities: scanned_caps.clone(),
            certified,
        };
        let offered = OfferedSide {
            capabilities: offered_caps.clone(),
            components: offered_components.clone(),
        };

        let report = preflight(&declared, &scanned, &offered);
        let expected_pass = certified
            && scanned_caps.is_subset(&declared_caps)
            && declared_caps.is_subset(&offered_caps)
            && scanned_caps.is_subset(&offered_caps)
            && declared_components.is_subset(&offered_components);
        prop_assert_eq!(report.passes(), expected_pass);
        prop_assert_eq!(report.blocking().next().is_none(), expected_pass);

        // Over-declaration (declared \ scanned) is advisory and never blocks on its own.
        for d in &report.disagreements {
            if d.kind == DisagreementKind::DeclaredNotScanned {
                prop_assert!(!d.kind.is_blocking());
            } else {
                prop_assert!(d.kind.is_blocking());
            }
        }

        // Rendered compatibility text header matches pass/fail verdict deterministically.
        let text = render_compatibility(&report);
        if report.passes() {
            prop_assert!(text.starts_with("Capability compatibility passed."));
        } else {
            prop_assert!(text.starts_with("Capability compatibility blocked."));
        }
        prop_assert_eq!(&text, &render_compatibility(&report));
    }

    #[test]
    fn preflight_passing_is_monotonic_in_offered_side(
        declared_caps in arb_cap_set(),
        scanned_caps in arb_cap_set(),
        offered_caps in arb_cap_set(),
        extra_caps in arb_cap_set(),
        declared_components in arb_component_set(),
        offered_components in arb_component_set(),
        extra_components in arb_component_set(),
        certified in any::<bool>(),
    ) {
        let declared = DeclaredSide {
            capabilities: declared_caps,
            components: declared_components,
        };
        let scanned = ScannedSide {
            capabilities: scanned_caps,
            certified,
        };
        let offered = OfferedSide {
            capabilities: offered_caps.clone(),
            components: offered_components.clone(),
        };
        let mut wider_caps = offered_caps;
        wider_caps.extend(extra_caps);
        let mut wider_components = offered_components;
        wider_components.extend(extra_components);
        let wider = OfferedSide {
            capabilities: wider_caps,
            components: wider_components,
        };

        let base_report = preflight(&declared, &scanned, &offered);
        let wider_report = preflight(&declared, &scanned, &wider);
        if base_report.passes() {
            prop_assert!(wider_report.passes());
        }
    }

    #[test]
    fn specialization_manifest_digest_is_order_independent_and_eval_consistent(
        sev_a in arb_severity(),
        sev_b in arb_severity(),
        kind_a in arb_spec_kind(),
        kind_b in arb_spec_kind(),
        offered in arb_cap_set(),
    ) {
        let entry_a = SpecializationEntry {
            id: "spec-a".to_owned(),
            platform: "roc-web-wasm".to_owned(),
            kind: kind_a,
            divergence: sev_a,
            summary: "Web rendering tweak".to_owned(),
            affects_other_platforms: sev_a == DivergenceSeverity::RulesDivergent,
            other_platform_behavior: "Standard semantic fallback".to_owned(),
            requires_capabilities: vec!["time.now".to_owned(), "players".to_owned()],
            params: BTreeMap::new(),
        };
        let entry_b = SpecializationEntry {
            id: "spec-b".to_owned(),
            platform: "roc-world".to_owned(),
            kind: kind_b,
            divergence: sev_b,
            summary: "Desktop input tweak".to_owned(),
            affects_other_platforms: sev_b == DivergenceSeverity::RulesDivergent,
            other_platform_behavior: "Standard semantic fallback".to_owned(),
            requires_capabilities: vec!["chat.say".to_owned()],
            params: BTreeMap::new(),
        };

        let eq_mode = if sev_a == DivergenceSeverity::RulesDivergent
            || sev_b == DivergenceSeverity::RulesDivergent
        {
            EquivalenceMode::PlatformDivergent
        } else {
            EquivalenceMode::IdenticalRules
        };

        let m1 = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: eq_mode,
            entries: vec![entry_a.clone(), entry_b.clone()],
        };
        let mut entry_a_rev = entry_a;
        entry_a_rev.requires_capabilities.reverse();
        let m2 = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: eq_mode,
            entries: vec![entry_b, entry_a_rev],
        };

        prop_assert_eq!(validate_specializations(&m1, None, &PROVIDER_REGISTRY), Ok(()));
        prop_assert_eq!(m1.canonical_bytes(), m2.canonical_bytes());
        prop_assert_eq!(m1.digest(), m2.digest());
        prop_assert_eq!(m1.digest_hex().len(), 64);

        let eval = evaluate_specializations(&m1, "roc-web-wasm", &offered);
        prop_assert_eq!(eval.highest_divergence, sev_a.max(sev_b));
        prop_assert_eq!(
            eval.requires_blocking_interstitial,
            sev_a.requires_blocking_interstitial() || sev_b.requires_blocking_interstitial()
        );
        prop_assert_eq!(eval.active_here.len(), 1);
        prop_assert_eq!(eval.other_platforms.len(), 1);
        let has_req = offered.contains("time.now") && offered.contains("players");
        prop_assert_eq!(eval.missing_capabilities.is_empty(), has_req);
        prop_assert_eq!(eval.passes(), !eval.requires_blocking_interstitial && has_req);

        let card = eval.render_parity_card("demo-world");
        prop_assert!(card.contains("roc-web-wasm"));
        prop_assert!(card.contains("demo-world"));
    }

    #[test]
    fn specialization_validation_fails_closed_on_bad_schema_or_empty_entries(
        bad_ver in 2u32..100,
    ) {
        let bad_schema = SpecializationManifest {
            schema_version: bad_ver,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: Vec::new(),
        };
        prop_assert_eq!(
            validate_specializations(&bad_schema, None, &PROVIDER_REGISTRY),
            Err(SpecializationError::UnsupportedSchemaVersion(bad_ver))
        );

        let empty = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: Vec::new(),
        };
        prop_assert_eq!(
            validate_specializations(&empty, None, &PROVIDER_REGISTRY),
            Err(SpecializationError::EmptyEntries)
        );
    }
}
