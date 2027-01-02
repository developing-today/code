//! Property-based tests for `id_caps::platform_operand` (Run 124316z).
//!
//! Covers `evaluate_on_platform` integration vs. degradation vs. `RequiredAbsent`
//! refusal semantics, `MissingComponent` precedence over `MissingCapabilities`,
//! mode preservation (`Embed` vs. `Integrate`), degradation monotonicity, and
//! equivalence with `composition_purity::evaluate` when specializations are
//! empty or filtered to backed entries.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use id_caps::composition_purity::{self, CapabilityProfile, CompositionMode};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{PLATFORM_FORMAT_VERSION, PlatformDeclaration};
use id_caps::platform_operand::{
    Absence, Degraded, Fallback, OptionalSpecialization, evaluate_on_platform,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const COMPONENT_POOL: [&str; 5] = ["accelerator", "canvas", "stills", "audio", "tls"];
const PURE_CAP_POOL: [&str; 4] = ["layout.self", "Screen", "canvas.draw", "math.eval"];
const IMPURE_CAP_POOL: [&str; 4] = ["gpu.compute", "net.fetch", "fs.read", "audio.out"];

fn arb_mode() -> impl Strategy<Value = CompositionMode> {
    prop_oneof![
        Just(CompositionMode::Embed),
        Just(CompositionMode::Integrate),
    ]
}

fn arb_fallback() -> impl Strategy<Value = Fallback> {
    prop_oneof![Just(Fallback::Unspecialized), Just(Fallback::Refuse)]
}

fn arb_subset(pool: &'static [&'static str]) -> impl Strategy<Value = BTreeSet<String>> {
    proptest::collection::vec(any::<bool>(), pool.len()).prop_map(move |mask| {
        pool.iter()
            .zip(mask)
            .filter_map(|(item, keep)| keep.then(|| (*item).to_owned()))
            .collect()
    })
}

fn arb_profile() -> impl Strategy<Value = CapabilityProfile> {
    (
        arb_subset(&PURE_CAP_POOL),
        arb_subset(&IMPURE_CAP_POOL),
        any::<bool>(),
    )
        .prop_map(|(pure, impure, certified)| CapabilityProfile {
            pure,
            impure,
            certified,
        })
}

fn arb_declaration() -> impl Strategy<Value = PlatformDeclaration> {
    (
        arb_subset(&COMPONENT_POOL),
        arb_subset(&PURE_CAP_POOL),
        arb_subset(&IMPURE_CAP_POOL),
    )
        .prop_map(|(components, pure_caps, impure_caps)| {
            let mut offered: Vec<String> = pure_caps.into_iter().collect();
            offered.extend(impure_caps);
            PlatformDeclaration {
                format_version: PLATFORM_FORMAT_VERSION,
                platform: String::from("prop-platform"),
                identity: ProviderIdentity([17_u8; 32]),
                epoch: 1,
                version: ContractVersion { major: 1, minor: 0 },
                issued_at: 0,
                expires_at: None,
                components: components.into_iter().collect(),
                offered_capabilities: offered,
                reserved_extensions: Vec::new(),
            }
        })
}

fn arb_specialization() -> impl Strategy<Value = OptionalSpecialization> {
    (
        proptest::sample::select(&COMPONENT_POOL[..]),
        arb_profile(),
        arb_fallback(),
    )
        .prop_map(|(component, profile, fallback)| OptionalSpecialization {
            component: component.to_owned(),
            profile,
            fallback,
        })
}

fn expected_absence(
    declaration: &PlatformDeclaration,
    spec: &OptionalSpecialization,
) -> Option<Absence> {
    if !declaration.provides_component(&spec.component) {
        return Some(Absence::MissingComponent);
    }
    let missing: Vec<String> = spec
        .profile
        .all()
        .into_iter()
        .filter(|cap| !declaration.offers_capability(cap))
        .collect();
    (!missing.is_empty()).then_some(Absence::MissingCapabilities(missing))
}

proptest! {
    #[test]
    fn empty_specializations_matches_direct_composition_purity_evaluate(
        mode in arb_mode(),
        parent in arb_profile(),
        child in arb_profile(),
        declaration in arb_declaration(),
    ) {
        let composed = evaluate_on_platform(
            mode,
            &parent,
            &child,
            &[],
            &declaration,
            &PROVIDER_REGISTRY,
        )
        .map_err(|err| TestCaseError::fail(err.to_string()))?;

        prop_assert!(composed.integrated.is_empty());
        prop_assert!(composed.degraded.is_empty());
        let direct = composition_purity::evaluate(mode, &parent, &child, &PROVIDER_REGISTRY);
        prop_assert_eq!(composed.outcome, direct);
    }

    #[test]
    fn backed_integrate_unbacked_degrade_and_required_refuse_in_exact_order(
        mode in arb_mode(),
        parent in arb_profile(),
        child in arb_profile(),
        declaration in arb_declaration(),
        specializations in proptest::collection::vec(arb_specialization(), 0..=6),
    ) {
        let mut expected_integrated = Vec::new();
        let mut expected_degraded = Vec::new();
        let mut expected_refused = Vec::new();

        for spec in &specializations {
            match expected_absence(&declaration, spec) {
                None => expected_integrated.push(spec.component.clone()),
                Some(why) => {
                    let entry = Degraded {
                        component: spec.component.clone(),
                        why,
                    };
                    match spec.fallback {
                        Fallback::Unspecialized => expected_degraded.push(entry),
                        Fallback::Refuse => expected_refused.push(entry),
                    }
                }
            }
        }

        let result = evaluate_on_platform(
            mode,
            &parent,
            &child,
            &specializations,
            &declaration,
            &PROVIDER_REGISTRY,
        );

        if !expected_refused.is_empty() {
            let err = match result {
                Err(err) => err,
                Ok(_) => return Err(TestCaseError::fail("expected RequiredAbsent error")),
            };
            prop_assert_eq!(&err.platform, &declaration.platform);
            prop_assert_eq!(&err.missing, &expected_refused);
            let rendered = err.to_string();
            let prefix = format!("platform {} lacks required specialization ", declaration.platform);
            prop_assert!(rendered.starts_with(&prefix));
            for entry in &expected_refused {
                prop_assert!(rendered.contains(&entry.component));
            }
        } else {
            let composed = result.map_err(|err| TestCaseError::fail(err.to_string()))?;
            prop_assert_eq!(&composed.integrated, &expected_integrated);
            prop_assert_eq!(&composed.degraded, &expected_degraded);
            prop_assert_eq!(
                composed.integrated.len() + composed.degraded.len(),
                specializations.len()
            );

            match mode {
                CompositionMode::Embed => {
                    prop_assert!(composed.outcome.unified.is_none());
                }
                CompositionMode::Integrate => {
                    let unified = match &composed.outcome.unified {
                        Some(profile) => profile,
                        None => return Err(TestCaseError::fail("expected unified profile")),
                    };
                    let unified_all = unified.all();
                    for cap in parent.all().into_iter().chain(child.all()) {
                        prop_assert!(unified_all.contains(&cap));
                    }
                    for spec in &specializations {
                        if expected_absence(&declaration, spec).is_none() {
                            for cap in spec.profile.all() {
                                prop_assert!(unified_all.contains(&cap));
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn unspecialized_degradation_has_zero_effect_on_composition_outcome(
        mode in arb_mode(),
        parent in arb_profile(),
        child in arb_profile(),
        declaration in arb_declaration(),
        raw_specs in proptest::collection::vec(arb_specialization(), 0..=6),
    ) {
        let all_unspecialized: Vec<OptionalSpecialization> = raw_specs
            .into_iter()
            .map(|mut spec| {
                spec.fallback = Fallback::Unspecialized;
                spec
            })
            .collect();

        let only_backed: Vec<OptionalSpecialization> = all_unspecialized
            .iter()
            .filter(|spec| expected_absence(&declaration, spec).is_none())
            .cloned()
            .collect();

        let with_degraded = evaluate_on_platform(
            mode,
            &parent,
            &child,
            &all_unspecialized,
            &declaration,
            &PROVIDER_REGISTRY,
        )
        .map_err(|err| TestCaseError::fail(err.to_string()))?;

        let without_degraded = evaluate_on_platform(
            mode,
            &parent,
            &child,
            &only_backed,
            &declaration,
            &PROVIDER_REGISTRY,
        )
        .map_err(|err| TestCaseError::fail(err.to_string()))?;

        prop_assert_eq!(with_degraded.outcome, without_degraded.outcome);
        prop_assert_eq!(with_degraded.integrated, without_degraded.integrated);
        prop_assert!(without_degraded.degraded.is_empty());
    }
}
