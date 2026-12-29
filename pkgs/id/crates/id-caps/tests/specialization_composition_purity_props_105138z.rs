//! Property-based tests for `specialization` and `composition_purity` invariants.
//!
//! Covers:
//! - `DivergenceSeverity` total ordering (`CosmeticOnly < ErgonomicEnhanced < FeatureExtended < RulesDivergent`) and `requires_blocking_interstitial` iff `RulesDivergent`
//! - `SpecializationManifest` order-independent `canonical_bytes` / `digest` / `digest_hex`, `entries_for_platform`, and `has_blocking_divergence`
//! - `CapabilityProfile` purity invariants (`is_pure == (impure_count == 0)`), `upsert` commutativity/idempotency, and `CompositionMode::Embed` vs `Integrate` isolation
//! - Cross-module invariant: lifting a `SpecializationEntry`'s `requires_capabilities` into a `CapabilityProfile` and evaluating `Embed` vs `Integrate` purity

use std::collections::{BTreeMap, BTreeSet};

use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, evaluate,
};
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, SPECIALIZATION_SCHEMA_VERSION,
    SpecializationEntry, SpecializationKind, SpecializationManifest,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_severity() -> impl Strategy<Value = DivergenceSeverity> {
    prop_oneof![
        Just(DivergenceSeverity::CosmeticOnly),
        Just(DivergenceSeverity::ErgonomicEnhanced),
        Just(DivergenceSeverity::FeatureExtended),
        Just(DivergenceSeverity::RulesDivergent),
    ]
}

fn arb_kind() -> impl Strategy<Value = SpecializationKind> {
    prop_oneof![
        Just(SpecializationKind::RawHtml),
        Just(SpecializationKind::RawCss),
        Just(SpecializationKind::KittyGraphics),
        Just(SpecializationKind::TerminalKeybindings),
        Just(SpecializationKind::LocalFsAccess),
        Just(SpecializationKind::NativeEngineHook),
    ]
}

fn make_entry(
    id: &str,
    platform: &str,
    kind: SpecializationKind,
    divergence: DivergenceSeverity,
    caps: Vec<String>,
) -> SpecializationEntry {
    SpecializationEntry {
        id: id.to_owned(),
        platform: platform.to_owned(),
        kind,
        divergence,
        summary: format!("Summary for {id}"),
        affects_other_platforms: divergence.is_rules_divergent(),
        other_platform_behavior: "Standard portable behavior".to_owned(),
        requires_capabilities: caps,
        params: BTreeMap::new(),
    }
}

proptest! {
    #[test]
    fn divergence_severity_ordering_and_interstitial_predicates(sev in arb_severity()) {
        prop_assert!(DivergenceSeverity::CosmeticOnly < DivergenceSeverity::ErgonomicEnhanced);
        prop_assert!(DivergenceSeverity::ErgonomicEnhanced < DivergenceSeverity::FeatureExtended);
        prop_assert!(DivergenceSeverity::FeatureExtended < DivergenceSeverity::RulesDivergent);
        prop_assert_eq!(sev.requires_blocking_interstitial(), sev == DivergenceSeverity::RulesDivergent);
        prop_assert_eq!(sev.is_rules_divergent(), sev == DivergenceSeverity::RulesDivergent);
        prop_assert_eq!(sev.is_cosmetic(), sev == DivergenceSeverity::CosmeticOnly);
        prop_assert!(sev.ordinal() <= 3);
        prop_assert!(!sev.wire_name().is_empty());
    }

    #[test]
    fn specialization_manifest_digest_is_entry_order_independent(
        sev_a in arb_severity(),
        sev_b in arb_severity(),
        kind_a in arb_kind(),
        kind_b in arb_kind(),
    ) {
        let e1 = make_entry("spec-a", "roc-world", kind_a, sev_a, vec!["chat.say".to_owned()]);
        let e2 = make_entry("spec-b", "roc-web-wasm", kind_b, sev_b, vec!["world.info".to_owned()]);

        let m_fwd = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![e1.clone(), e2.clone()],
        };
        let m_rev = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![e2, e1],
        };

        prop_assert_eq!(m_fwd.canonical_bytes(), m_rev.canonical_bytes());
        prop_assert_eq!(m_fwd.digest(), m_rev.digest());
        prop_assert_eq!(m_fwd.digest_hex(), m_rev.digest_hex());
        prop_assert_eq!(m_fwd.digest_hex().len(), 64);
        prop_assert_eq!(m_fwd.entry_count(), 2);
        prop_assert_eq!(m_fwd.entries_for_platform("roc-world").len(), 1);
        prop_assert_eq!(
            m_fwd.has_blocking_divergence(),
            sev_a.requires_blocking_interstitial() || sev_b.requires_blocking_interstitial()
        );
        prop_assert_eq!(m_fwd.max_divergence(), Some(sev_a.max(sev_b)));
    }

    #[test]
    fn capability_profile_upsert_and_embed_vs_integrate_purity(
        parent_impure in any::<bool>(),
        child_impure in any::<bool>(),
        embed in any::<bool>(),
    ) {
        let mut p_names = BTreeSet::from(["world.info".to_owned()]);
        if parent_impure {
            p_names.insert("http.fetch".to_owned());
        }
        let mut c_names = BTreeSet::from(["chat.say".to_owned()]);
        if child_impure {
            c_names.insert("fs.sandbox.write".to_owned());
        }
        let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &p_names);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &c_names);

        prop_assert_eq!(parent.is_pure(), parent.impure_count() == 0);
        prop_assert_eq!(parent.pure_count() + parent.impure_count(), parent.total_count());
        prop_assert_eq!(parent.upsert(&child), child.upsert(&parent));
        prop_assert_eq!(parent.upsert(&parent), parent);

        let mode = if embed {
            CompositionMode::Embed
        } else {
            CompositionMode::Integrate
        };
        let outcome = evaluate(mode, &parent, &child, &PROVIDER_REGISTRY);
        prop_assert_eq!(outcome.is_isolated(), embed);
        prop_assert_eq!(outcome.is_unified(), !embed);
    }

    #[test]
    fn specialization_caps_lift_into_composition_purity_profile(
        sev in arb_severity(),
        include_fetch in any::<bool>(),
    ) {
        let mut req_caps = vec!["world.info".to_owned()];
        if include_fetch {
            req_caps.push("http.fetch".to_owned());
        }
        let entry = make_entry("spec-net", "roc-world", SpecializationKind::RawHttpHeaders, sev, req_caps);
        let spec_set: BTreeSet<String> = entry.requires_capabilities.iter().cloned().collect();
        let spec_profile = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &spec_set);
        let base_parent = CapabilityProfile::empty_pure();

        let embed_out = evaluate(CompositionMode::Embed, &base_parent, &spec_profile, &PROVIDER_REGISTRY);
        let integ_out = evaluate(CompositionMode::Integrate, &base_parent, &spec_profile, &PROVIDER_REGISTRY);
        prop_assert!(embed_out.is_isolated());
        prop_assert!(integ_out.is_unified());
        prop_assert_eq!(entry.requires_interstitial(), sev.requires_blocking_interstitial());
    }
}
