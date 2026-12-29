//! Cross-module property-based tests for `id_caps::composition_purity` and
//! `id_caps::specialization` (run `193758z`, Refs #4403, Refs #25105).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, ISOLATION_BOUNDARY_VIOLATION, check_cross_boundary_call,
    evaluate,
};
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, SPECIALIZATION_SCHEMA_VERSION,
    SpecializationEntry, SpecializationError, SpecializationKind, SpecializationManifest,
    evaluate_specializations, validate_specializations,
};
use id_caps::world_caps::{CapError, PROVIDER_REGISTRY};
use proptest::prelude::*;

fn sample_cap_names() -> Vec<String> {
    let mut names: Vec<String> = PROVIDER_REGISTRY
        .entries()
        .iter()
        .take(16)
        .map(|entry| entry.name.to_owned())
        .collect();
    names.push("unregistered.custom.cap".to_owned());
    names.push("<unknown>".to_owned());
    names
}

fn registered_cap_names() -> Vec<String> {
    PROVIDER_REGISTRY
        .entries()
        .iter()
        .filter(|entry| entry.name != "RegistryProbe")
        .take(12)
        .map(|entry| entry.name.to_owned())
        .collect()
}

fn arb_name_set() -> impl Strategy<Value = BTreeSet<String>> {
    let pool = sample_cap_names();
    proptest::collection::btree_set(proptest::sample::select(pool), 0..=8)
}

fn arb_registered_cap_vec() -> impl Strategy<Value = Vec<String>> {
    let pool = registered_cap_names();
    proptest::collection::vec(proptest::sample::select(pool), 0..=4)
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

fn arb_non_rules_severity() -> impl Strategy<Value = DivergenceSeverity> {
    prop_oneof![
        Just(DivergenceSeverity::CosmeticOnly),
        Just(DivergenceSeverity::ErgonomicEnhanced),
        Just(DivergenceSeverity::FeatureExtended),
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

fn arb_platform() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("roc-world".to_owned()),
        Just("roc-web-wasm".to_owned()),
        Just("roc-stdio".to_owned()),
        Just("android-launchpad".to_owned()),
    ]
}

fn make_entry(
    id: &str,
    platform: String,
    kind: SpecializationKind,
    divergence: DivergenceSeverity,
    affects_other_platforms: bool,
    requires_capabilities: Vec<String>,
) -> SpecializationEntry {
    SpecializationEntry {
        id: id.to_owned(),
        platform,
        kind,
        divergence,
        summary: "Platform specialization summary".to_owned(),
        affects_other_platforms,
        other_platform_behavior: "Portable semantic/1 fallback".to_owned(),
        requires_capabilities,
        params: BTreeMap::new(),
    }
}

proptest! {
    #[test]
    fn prop_capability_profile_upsert_semilattice_laws(
        a_names in arb_name_set(),
        b_names in arb_name_set(),
        c_names in arb_name_set(),
    ) {
        let a = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &a_names);
        let b = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &b_names);
        let c = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &c_names);

        prop_assert!(a.pure.is_disjoint(&a.impure));
        prop_assert_eq!(a.pure_count() + a.impure_count(), a.total_count());
        prop_assert_eq!(a.is_pure(), a.impure.is_empty() && a.certified);

        // Semilattice laws: commutativity, associativity, idempotence, identity.
        prop_assert_eq!(a.upsert(&b), b.upsert(&a));
        prop_assert_eq!(a.upsert(&b).upsert(&c), a.upsert(&b.upsert(&c)));
        prop_assert_eq!(a.upsert(&a), a.clone());
        prop_assert_eq!(a.upsert(&CapabilityProfile::empty_pure()), a.clone());
        prop_assert_eq!(a.upsert(&b).certified, a.certified && b.certified);
    }

    #[test]
    fn prop_embed_vs_integrate_isolation_and_ipc_refusal(
        parent_names in arb_name_set(),
        child_names in arb_name_set(),
        cap_label in "[a-z][a-z0-9._-]{1,16}",
    ) {
        let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_names);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);

        let embedded = evaluate(CompositionMode::Embed, &parent, &child, &PROVIDER_REGISTRY);
        prop_assert!(embedded.is_isolated());
        prop_assert!(!embedded.is_unified());
        prop_assert!(!embedded.allow_direct_ipc);
        prop_assert_eq!(embedded.parent_effective, parent.clone());
        prop_assert_eq!(embedded.child_effective, child.clone());
        prop_assert!(embedded.unified.is_none());
        prop_assert!(embedded.unified_disclosure.is_none());

        let Err(refusal) = check_cross_boundary_call(
            CompositionMode::Embed,
            "outer-layout",
            "inner-widget",
            &cap_label,
        ) else {
            return Err(TestCaseError::fail("Embed cross-boundary call must fail closed"));
        };
        prop_assert_eq!(refusal.code, ISOLATION_BOUNDARY_VIOLATION);
        prop_assert_eq!(refusal.to_cap_error(), CapError::isolation_boundary_violation());

        let integrated = evaluate(CompositionMode::Integrate, &parent, &child, &PROVIDER_REGISTRY);
        prop_assert!(!integrated.is_isolated());
        prop_assert!(integrated.is_unified());
        prop_assert!(integrated.allow_direct_ipc);
        let expected = parent.upsert(&child);
        prop_assert_eq!(integrated.unified.as_ref(), Some(&expected));
        prop_assert_eq!(integrated.parent_effective, expected.clone());
        prop_assert_eq!(integrated.child_effective, expected);
        prop_assert!(check_cross_boundary_call(
            CompositionMode::Integrate,
            "outer-layout",
            "inner-widget",
            &cap_label,
        )
        .is_ok());
    }

    #[test]
    fn prop_specialization_digest_order_invariance_and_fail_closed_validation(
        p1 in arb_platform(),
        p2 in arb_platform(),
        k1 in arb_kind(),
        k2 in arb_kind(),
        s1 in arb_non_rules_severity(),
        s2 in arb_non_rules_severity(),
        c1 in arb_registered_cap_vec(),
        c2 in arb_registered_cap_vec(),
    ) {
        let e1 = make_entry("spec-alpha", p1, k1, s1, false, c1);
        let e2 = make_entry("spec-beta", p2, k2, s2, false, c2);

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
            entries: vec![e2, e1.clone()],
        };

        prop_assert!(validate_specializations(&m_fwd, None, &PROVIDER_REGISTRY).is_ok());
        prop_assert!(validate_specializations(&m_rev, None, &PROVIDER_REGISTRY).is_ok());
        prop_assert_eq!(m_fwd.canonical_bytes(), m_rev.canonical_bytes());
        prop_assert_eq!(m_fwd.digest(), m_rev.digest());
        prop_assert_eq!(m_fwd.digest_hex(), m_rev.digest_hex());

        // Fail-closed: IdenticalRules with RulesDivergent must fail with EquivalenceContradiction.
        let mut contradictory_entry = e1;
        contradictory_entry.divergence = DivergenceSeverity::RulesDivergent;
        let contradictory = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![contradictory_entry],
        };
        prop_assert!(
            matches!(
                validate_specializations(&contradictory, None, &PROVIDER_REGISTRY),
                Err(SpecializationError::EquivalenceContradiction { .. })
            ),
            "expected EquivalenceContradiction"
        );
    }

    #[test]
    fn prop_cross_module_specialization_preflight_and_purity_composition(
        target_platform in arb_platform(),
        client_platform in arb_platform(),
        kind in arb_kind(),
        severity in arb_severity(),
        req_caps in arb_registered_cap_vec(),
        offer_all in any::<bool>(),
    ) {
        let entry = make_entry(
            "spec-xmod",
            target_platform.clone(),
            kind,
            severity,
            false,
            req_caps.clone(),
        );
        let manifest = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::PlatformDivergent,
            entries: vec![entry],
        };
        prop_assert!(validate_specializations(&manifest, None, &PROVIDER_REGISTRY).is_ok());

        let offered: BTreeSet<String> = if offer_all {
            req_caps.iter().cloned().collect()
        } else {
            BTreeSet::new()
        };
        let preflight = evaluate_specializations(&manifest, &client_platform, &offered);
        if client_platform == target_platform {
            prop_assert_eq!(preflight.active_here.len(), 1);
            prop_assert!(preflight.other_platforms.is_empty());
            if offer_all {
                prop_assert!(preflight.missing_capabilities.is_empty());
                prop_assert_eq!(preflight.passes(), !severity.is_rules_divergent());
            } else {
                let unique_req: BTreeSet<String> = req_caps.iter().cloned().collect();
                prop_assert_eq!(preflight.missing_capabilities, unique_req);
            }
        } else {
            prop_assert!(preflight.active_here.is_empty());
            prop_assert_eq!(preflight.other_platforms.len(), 1);
            prop_assert!(preflight.missing_capabilities.is_empty());
        }

        // Cross-module purity law: embedding a specialized child never pollutes
        // a pure outer host, whereas integrating merges the specialization's caps.
        let pure_host = CapabilityProfile::empty_pure();
        let spec_cap_set: BTreeSet<String> = req_caps.into_iter().collect();
        let spec_profile = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &spec_cap_set);

        let embed_out = evaluate(
            CompositionMode::Embed,
            &pure_host,
            &spec_profile,
            &PROVIDER_REGISTRY,
        );
        prop_assert!(embed_out.parent_effective.is_pure());
        prop_assert_eq!(embed_out.child_effective, spec_profile.clone());

        let integrate_out = evaluate(
            CompositionMode::Integrate,
            &pure_host,
            &spec_profile,
            &PROVIDER_REGISTRY,
        );
        prop_assert_eq!(
            integrate_out.parent_effective.is_pure(),
            spec_profile.is_pure()
        );
    }
}
