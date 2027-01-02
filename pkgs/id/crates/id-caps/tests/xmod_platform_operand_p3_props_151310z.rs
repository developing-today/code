//! Pass-3 property-based tests for `id_caps::platform_operand` (IDEA-0526).
//!
//! Pins conservation/ordering of integrated vs. degraded vs. refused
//! specializations, `Embed` parent isolation, `Integrate` unified purity
//! monotonicity, degradation monotonicity under restricted declarations,
//! selective certification propagation, empty-profile component gating, and
//! canonical sorted `MissingCapabilities` reporting.

use std::collections::BTreeSet;

use id_caps::composition_purity::{self, CapabilityProfile, CompositionMode};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{PLATFORM_FORMAT_VERSION, PlatformDeclaration};
use id_caps::platform_operand::{Absence, Fallback, OptionalSpecialization, evaluate_on_platform};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const COMPONENT_POOL: &[&str] = &[
    "accelerator",
    "canvas",
    "stills",
    "tls",
    "audio",
    "codec",
    "haptics",
    "xr.compositor",
];

const PURE_CAP_POOL: &[&str] = &[
    "layout.self",
    "Screen",
    "canvas.draw",
    "math.simd",
    "text.shape",
];

const IMPURE_CAP_POOL: &[&str] = &[
    "gpu.compute",
    "camera.capture",
    "net.tls",
    "audio.mic",
    "fs.temp",
];

fn arb_mode() -> impl Strategy<Value = CompositionMode> {
    prop_oneof![
        Just(CompositionMode::Embed),
        Just(CompositionMode::Integrate),
    ]
}

fn arb_fallback() -> impl Strategy<Value = Fallback> {
    prop_oneof![Just(Fallback::Unspecialized), Just(Fallback::Refuse)]
}

fn arb_component() -> impl Strategy<Value = String> {
    prop::sample::select(COMPONENT_POOL).prop_map(str::to_owned)
}

fn arb_cap_subset(pool: &'static [&'static str]) -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(prop::sample::select(pool).prop_map(str::to_owned), 0..=4)
}

fn arb_profile() -> impl Strategy<Value = CapabilityProfile> {
    (
        arb_cap_subset(PURE_CAP_POOL),
        arb_cap_subset(IMPURE_CAP_POOL),
        any::<bool>(),
    )
        .prop_map(|(pure, impure, certified)| CapabilityProfile {
            pure,
            impure,
            certified,
        })
}

fn arb_specialization() -> impl Strategy<Value = OptionalSpecialization> {
    (arb_component(), arb_profile(), arb_fallback()).prop_map(
        |(component, profile, fallback)| OptionalSpecialization {
            component,
            profile,
            fallback,
        },
    )
}

fn arb_unspecialized() -> impl Strategy<Value = OptionalSpecialization> {
    (arb_component(), arb_profile()).prop_map(|(component, profile)| OptionalSpecialization {
        component,
        profile,
        fallback: Fallback::Unspecialized,
    })
}

fn make_declaration(
    platform_name: String,
    components: Vec<String>,
    offered_capabilities: Vec<String>,
) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: platform_name,
        identity: ProviderIdentity([7; 32]),
        epoch: 1,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 0,
        expires_at: None,
        components,
        offered_capabilities,
        reserved_extensions: Vec::new(),
    }
}

fn arb_declaration() -> impl Strategy<Value = PlatformDeclaration> {
    let platform_name = prop::sample::select(&["desk", "handheld", "xr", "edge", "cloud"])
        .prop_map(str::to_owned);
    let components = prop::collection::vec(arb_component(), 0..=6);
    let offered = prop::collection::vec(
        prop_oneof![
            prop::sample::select(PURE_CAP_POOL).prop_map(str::to_owned),
            prop::sample::select(IMPURE_CAP_POOL).prop_map(str::to_owned),
        ],
        0..=8,
    );
    (platform_name, components, offered).prop_map(|(name, comps, caps)| {
        make_declaration(name, comps, caps)
    })
}

fn is_backed(decl: &PlatformDeclaration, spec: &OptionalSpecialization) -> bool {
    decl.provides_component(&spec.component)
        && spec
            .profile
            .all()
            .iter()
            .all(|cap| decl.offers_capability(cap))
}

proptest! {
    #[test]
    fn prop_partition_conservation_and_order_preservation(
        mode in arb_mode(),
        parent in arb_profile(),
        child in arb_profile(),
        specs in prop::collection::vec(arb_specialization(), 0..=6),
        decl in arb_declaration(),
    ) {
        let expected_refused: Vec<&OptionalSpecialization> = specs
            .iter()
            .filter(|s| s.fallback == Fallback::Refuse && !is_backed(&decl, s))
            .collect();

        let res = evaluate_on_platform(mode, &parent, &child, &specs, &decl, &PROVIDER_REGISTRY);

        if !expected_refused.is_empty() {
            let Err(refusal) = res else {
                return Err(TestCaseError::fail("expected RequiredAbsent when Refuse specialization is unbacked"));
            };
            prop_assert_eq!(&refusal.platform, &decl.platform);
            prop_assert_eq!(refusal.missing.len(), expected_refused.len());

            let expected_names: Vec<&str> = expected_refused
                .iter()
                .map(|s| s.component.as_str())
                .collect();
            let actual_names: Vec<&str> = refusal
                .missing
                .iter()
                .map(|d| d.component.as_str())
                .collect();
            prop_assert_eq!(&actual_names, &expected_names);

            let expected_display = format!(
                "platform {} lacks required specialization {}",
                decl.platform,
                expected_names.join(", ")
            );
            prop_assert_eq!(format!("{refusal}"), expected_display);
        } else {
            let Ok(comp) = res else {
                return Err(TestCaseError::fail("expected Ok when no Refuse specialization is unbacked"));
            };
            prop_assert_eq!(comp.integrated.len() + comp.degraded.len(), specs.len());

            let expected_integrated: Vec<String> = specs
                .iter()
                .filter(|s| is_backed(&decl, s))
                .map(|s| s.component.clone())
                .collect();
            let expected_degraded: Vec<String> = specs
                .iter()
                .filter(|s| !is_backed(&decl, s))
                .map(|s| s.component.clone())
                .collect();

            prop_assert_eq!(&comp.integrated, &expected_integrated);
            let actual_degraded: Vec<String> = comp
                .degraded
                .iter()
                .map(|d| d.component.clone())
                .collect();
            prop_assert_eq!(&actual_degraded, &expected_degraded);

            for entry in &comp.degraded {
                match &entry.why {
                    Absence::MissingComponent => {
                        prop_assert!(!decl.provides_component(&entry.component));
                    }
                    Absence::MissingCapabilities(caps) => {
                        prop_assert!(decl.provides_component(&entry.component));
                        prop_assert!(!caps.is_empty());
                        for cap in caps {
                            prop_assert!(!decl.offers_capability(cap));
                        }
                        let mut sorted = caps.clone();
                        sorted.sort();
                        sorted.dedup();
                        prop_assert_eq!(caps, &sorted);
                    }
                }
            }
        }
    }

    #[test]
    fn prop_embed_mode_parent_isolation_invariant(
        parent in arb_profile(),
        child in arb_profile(),
        specs in prop::collection::vec(arb_unspecialized(), 0..=6),
        decl in arb_declaration(),
    ) {
        let Ok(comp) = evaluate_on_platform(
            CompositionMode::Embed,
            &parent,
            &child,
            &specs,
            &decl,
            &PROVIDER_REGISTRY,
        ) else {
            return Err(TestCaseError::fail("Unspecialized specs must never refuse"));
        };

        prop_assert!(comp.outcome.is_isolated());
        prop_assert!(comp.outcome.unified.is_none());
        prop_assert!(!comp.outcome.allow_direct_ipc);
        prop_assert_eq!(&comp.outcome.parent_effective, &parent);

        let mut expected_child_caps = child.all();
        for spec in &specs {
            if is_backed(&decl, spec) {
                expected_child_caps.extend(spec.profile.all());
            }
        }
        prop_assert_eq!(comp.outcome.child_effective.all(), expected_child_caps);
    }

    #[test]
    fn prop_integrate_mode_unified_and_purity_monotonicity(
        parent in arb_profile(),
        child in arb_profile(),
        specs in prop::collection::vec(arb_unspecialized(), 0..=6),
        decl in arb_declaration(),
    ) {
        let Ok(comp) = evaluate_on_platform(
            CompositionMode::Integrate,
            &parent,
            &child,
            &specs,
            &decl,
            &PROVIDER_REGISTRY,
        ) else {
            return Err(TestCaseError::fail("Unspecialized specs must never refuse"));
        };

        prop_assert!(comp.outcome.is_unified());
        let Some(ref unified) = comp.outcome.unified else {
            return Err(TestCaseError::fail("Integrate outcome must contain unified profile"));
        };

        let expected_unified = parent.upsert(&comp.outcome.child_effective);
        prop_assert_eq!(unified, &expected_unified);

        let plain = composition_purity::evaluate(
            CompositionMode::Integrate,
            &parent,
            &child,
            &PROVIDER_REGISTRY,
        );
        let Some(ref plain_unified) = plain.unified else {
            return Err(TestCaseError::fail("plain Integrate outcome must contain unified profile"));
        };

        prop_assert!(plain_unified.all().is_subset(&unified.all()));
        if unified.is_pure() {
            prop_assert!(parent.is_pure());
            prop_assert!(child.is_pure());
            for spec in &specs {
                if is_backed(&decl, spec) {
                    prop_assert!(spec.profile.is_pure());
                }
            }
        }
    }

    #[test]
    fn prop_degradation_never_escalates_capabilities_or_breaks_plain_equivalence(
        mode in arb_mode(),
        parent in arb_profile(),
        child in arb_profile(),
        specs in prop::collection::vec(arb_unspecialized(), 0..=6),
        decl_sup in arb_declaration(),
        keep_comp_mask in prop::collection::vec(any::<bool>(), 6),
        keep_cap_mask in prop::collection::vec(any::<bool>(), 8),
    ) {
        let sub_components: Vec<String> = decl_sup
            .components
            .iter()
            .enumerate()
            .filter(|(i, _)| keep_comp_mask.get(*i).copied().unwrap_or(false))
            .map(|(_, c)| c.clone())
            .collect();
        let sub_caps: Vec<String> = decl_sup
            .offered_capabilities
            .iter()
            .enumerate()
            .filter(|(i, _)| keep_cap_mask.get(*i).copied().unwrap_or(false))
            .map(|(_, c)| c.clone())
            .collect();

        let decl_sub = make_declaration(decl_sup.platform.clone(), sub_components, sub_caps);

        let Ok(comp_sup) = evaluate_on_platform(
            mode,
            &parent,
            &child,
            &specs,
            &decl_sup,
            &PROVIDER_REGISTRY,
        ) else {
            return Err(TestCaseError::fail("Unspecialized specs must never refuse on superset"));
        };
        let Ok(comp_sub) = evaluate_on_platform(
            mode,
            &parent,
            &child,
            &specs,
            &decl_sub,
            &PROVIDER_REGISTRY,
        ) else {
            return Err(TestCaseError::fail("Unspecialized specs must never refuse on subset"));
        };

        prop_assert!(comp_sub.integrated.len() <= comp_sup.integrated.len());
        prop_assert!(
            comp_sub
                .outcome
                .child_effective
                .all()
                .is_subset(&comp_sup.outcome.child_effective.all())
        );
        if let (Some(u_sub), Some(u_sup)) = (&comp_sub.outcome.unified, &comp_sup.outcome.unified) {
            prop_assert!(u_sub.all().is_subset(&u_sup.all()));
        }

        if comp_sub.integrated.is_empty() {
            let plain = composition_purity::evaluate(mode, &parent, &child, &PROVIDER_REGISTRY);
            prop_assert_eq!(comp_sub.outcome, plain);
        }
    }

    #[test]
    fn prop_certification_propagation_only_from_integrated_specializations(
        mode in arb_mode(),
        mut parent in arb_profile(),
        mut child in arb_profile(),
        specs in prop::collection::vec(arb_unspecialized(), 0..=6),
        decl in arb_declaration(),
    ) {
        parent.certified = true;
        child.certified = true;

        let Ok(comp) = evaluate_on_platform(
            mode,
            &parent,
            &child,
            &specs,
            &decl,
            &PROVIDER_REGISTRY,
        ) else {
            return Err(TestCaseError::fail("Unspecialized specs must never refuse"));
        };

        let all_integrated_certified = specs
            .iter()
            .filter(|s| is_backed(&decl, s))
            .all(|s| s.profile.certified);

        prop_assert_eq!(comp.outcome.child_effective.certified, all_integrated_certified);
        if let Some(ref unified) = comp.outcome.unified {
            prop_assert_eq!(unified.certified, all_integrated_certified);
        }
    }

    #[test]
    fn prop_empty_profile_specialization_still_requires_component_presence(
        mode in arb_mode(),
        component in arb_component(),
        fallback in arb_fallback(),
        decl in arb_declaration(),
    ) {
        let spec = OptionalSpecialization {
            component: component.clone(),
            profile: CapabilityProfile::empty_pure(),
            fallback,
        };
        let parent = CapabilityProfile::empty_pure();
        let child = CapabilityProfile::empty_pure();

        let res = evaluate_on_platform(mode, &parent, &child, &[spec], &decl, &PROVIDER_REGISTRY);
        if decl.provides_component(&component) {
            let Ok(comp) = res else {
                return Err(TestCaseError::fail("provided component with empty profile must integrate"));
            };
            prop_assert_eq!(comp.integrated, vec![component]);
            prop_assert!(comp.degraded.is_empty());
        } else {
            match fallback {
                Fallback::Unspecialized => {
                    let Ok(comp) = res else {
                        return Err(TestCaseError::fail("Unspecialized missing component must degrade"));
                    };
                    prop_assert!(comp.integrated.is_empty());
                    prop_assert_eq!(comp.degraded.len(), 1);
                    prop_assert_eq!(&comp.degraded[0].why, &Absence::MissingComponent);
                }
                Fallback::Refuse => {
                    let Err(refusal) = res else {
                        return Err(TestCaseError::fail("Refuse missing component must err"));
                    };
                    prop_assert_eq!(refusal.missing.len(), 1);
                    prop_assert_eq!(&refusal.missing[0].why, &Absence::MissingComponent);
                }
            }
        }
    }

    #[test]
    fn prop_missing_capabilities_order_is_canonical_and_exact(
        component in arb_component(),
        pure in arb_cap_subset(PURE_CAP_POOL),
        impure in arb_cap_subset(IMPURE_CAP_POOL),
        offered in prop::collection::btree_set(
            prop_oneof![
                prop::sample::select(PURE_CAP_POOL).prop_map(str::to_owned),
                prop::sample::select(IMPURE_CAP_POOL).prop_map(str::to_owned),
            ],
            0..=6,
        ),
    ) {
        let profile = CapabilityProfile {
            pure,
            impure,
            certified: true,
        };
        let expected_missing: Vec<String> = profile
            .all()
            .into_iter()
            .filter(|cap| !offered.contains(cap))
            .collect();

        let decl = make_declaration(
            "desk".to_owned(),
            vec![component.clone()],
            offered.into_iter().collect(),
        );
        let spec = OptionalSpecialization {
            component: component.clone(),
            profile,
            fallback: Fallback::Unspecialized,
        };

        let Ok(comp) = evaluate_on_platform(
            CompositionMode::Embed,
            &CapabilityProfile::empty_pure(),
            &CapabilityProfile::empty_pure(),
            &[spec],
            &decl,
            &PROVIDER_REGISTRY,
        ) else {
            return Err(TestCaseError::fail("Unspecialized spec must not refuse"));
        };

        if expected_missing.is_empty() {
            prop_assert_eq!(comp.integrated, vec![component]);
            prop_assert!(comp.degraded.is_empty());
        } else {
            prop_assert!(comp.integrated.is_empty());
            prop_assert_eq!(comp.degraded.len(), 1);
            prop_assert_eq!(
                &comp.degraded[0].why,
                &Absence::MissingCapabilities(expected_missing)
            );
        }
    }
}
