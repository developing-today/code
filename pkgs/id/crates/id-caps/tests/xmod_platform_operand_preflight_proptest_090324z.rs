//! Cross-module property-based tests for `platform_operand` x `preflight`
//! (`id-caps` audit run `2026-12-26T09:03:24Z`).
//!
//! Verifies alignment between [`id_caps::platform_operand::evaluate_on_platform`]
//! specialization integration/degradation/refusal and
//! [`id_caps::preflight::preflight_against_declaration`] component/capability
//! diagnostics, embed isolation preservation, and non-blocking compound disclosures.

use std::collections::BTreeSet;

use id_caps::composition_purity::{CapabilityProfile, CompositionMode};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{PLATFORM_FORMAT_VERSION, PlatformDeclaration};
use id_caps::platform_operand::{Absence, Fallback, OptionalSpecialization, evaluate_on_platform};
use id_caps::preflight::{
    CompoundDisclosure, DeclaredSide, DisagreementKind, OfferedSide, ScannedSide, preflight,
    preflight_against_declaration,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const COMP_POOL: &[&str] = &["accelerator", "canvas", "audio", "haptics"];
const CAP_POOL: &[&str] = &[
    "gpu.compute",
    "canvas.draw",
    "audio.play",
    "fs.scoped",
    "http.fetch",
    "layout.self",
];

fn arb_subset(pool: &'static [&'static str]) -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(0usize..pool.len(), 0..=pool.len())
        .prop_map(move |idxs| idxs.into_iter().map(|i| pool[i].to_owned()).collect())
}

fn make_platform(components: &BTreeSet<String>, offered: &BTreeSet<String>) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "desk".to_owned(),
        identity: ProviderIdentity([7; 32]),
        epoch: 1,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 0,
        expires_at: None,
        components: components.iter().cloned().collect(),
        offered_capabilities: offered.iter().cloned().collect(),
        reserved_extensions: Vec::new(),
    }
}

fn make_profile(
    pure: BTreeSet<String>,
    impure: BTreeSet<String>,
    certified: bool,
) -> CapabilityProfile {
    CapabilityProfile {
        pure,
        impure,
        certified,
    }
}

proptest! {
    #[test]
    fn specialization_integration_matches_preflight_component_and_cap_offers(
        plat_components in arb_subset(COMP_POOL),
        plat_caps in arb_subset(CAP_POOL),
        spec_comp_idx in 0usize..COMP_POOL.len(),
        spec_impure in arb_subset(CAP_POOL),
    ) {
        let comp_name = COMP_POOL[spec_comp_idx].to_owned();
        let decl = make_platform(&plat_components, &plat_caps);

        let parent = make_profile(BTreeSet::from(["layout.self".to_owned()]), BTreeSet::new(), true);
        let child = make_profile(BTreeSet::new(), BTreeSet::new(), true);
        let spec = OptionalSpecialization {
            component: comp_name.clone(),
            profile: make_profile(BTreeSet::new(), spec_impure.clone(), true),
            fallback: Fallback::Unspecialized,
        };

        let Ok(composed) = evaluate_on_platform(
            CompositionMode::Integrate,
            &parent,
            &child,
            std::slice::from_ref(&spec),
            &decl,
            &PROVIDER_REGISTRY,
        ) else {
            return Err(TestCaseError::fail("Unspecialized fallback must never return RequiredAbsent"));
        };

        let declared = DeclaredSide {
            capabilities: spec_impure.clone(),
            components: BTreeSet::from([comp_name.clone()]),
        };
        let scanned = ScannedSide {
            capabilities: spec_impure.clone(),
            certified: true,
        };
        let report = preflight_against_declaration(&declared, &scanned, &decl);

        let comp_missing = !plat_components.contains(&comp_name);
        let cap_missing = !spec_impure.is_subset(&plat_caps);

        prop_assert_eq!(report.passes(), !comp_missing && !cap_missing);
        if report.passes() {
            prop_assert_eq!(&composed.integrated, &vec![comp_name]);
            prop_assert!(composed.degraded.is_empty());
        } else {
            prop_assert!(composed.integrated.is_empty());
            prop_assert_eq!(composed.degraded.len(), 1);
            if comp_missing {
                prop_assert_eq!(&composed.degraded[0].why, &Absence::MissingComponent);
            } else {
                let Absence::MissingCapabilities(ref missing) = composed.degraded[0].why else {
                    return Err(TestCaseError::fail("expected MissingCapabilities when component exists"));
                };
                let expected: Vec<String> = spec_impure.difference(&plat_caps).cloned().collect();
                prop_assert_eq!(missing, &expected);
            }
        }
    }

    #[test]
    fn refuse_fallback_fails_closed_iff_preflight_blocks_specialization(
        plat_components in arb_subset(COMP_POOL),
        plat_caps in arb_subset(CAP_POOL),
        spec_comp_idx in 0usize..COMP_POOL.len(),
        spec_impure in arb_subset(CAP_POOL),
    ) {
        let comp_name = COMP_POOL[spec_comp_idx].to_owned();
        let decl = make_platform(&plat_components, &plat_caps);

        let parent = make_profile(BTreeSet::new(), BTreeSet::new(), true);
        let child = make_profile(BTreeSet::new(), BTreeSet::new(), true);
        let spec = OptionalSpecialization {
            component: comp_name.clone(),
            profile: make_profile(BTreeSet::new(), spec_impure.clone(), true),
            fallback: Fallback::Refuse,
        };

        let eval = evaluate_on_platform(
            CompositionMode::Integrate,
            &parent,
            &child,
            &[spec],
            &decl,
            &PROVIDER_REGISTRY,
        );

        let declared = DeclaredSide {
            capabilities: spec_impure.clone(),
            components: BTreeSet::from([comp_name.clone()]),
        };
        let scanned = ScannedSide {
            capabilities: spec_impure,
            certified: true,
        };
        let report = preflight_against_declaration(&declared, &scanned, &decl);

        prop_assert_eq!(eval.is_ok(), report.passes());
        if let Err(absent) = eval {
            prop_assert_eq!(absent.platform, decl.platform);
            prop_assert_eq!(absent.missing.len(), 1);
            prop_assert_eq!(absent.missing[0].component.as_str(), comp_name.as_str());
        }
    }

    #[test]
    fn embed_mode_preserves_isolation_and_compound_disclosures_never_block(
        plat_components in arb_subset(COMP_POOL),
        plat_caps in arb_subset(CAP_POOL),
        declared_caps in arb_subset(CAP_POOL),
        certified in any::<bool>(),
    ) {
        let decl = make_platform(&plat_components, &plat_caps);
        let parent = make_profile(BTreeSet::from(["layout.self".to_owned()]), BTreeSet::new(), true);
        let child = make_profile(BTreeSet::new(), declared_caps.clone(), certified);

        let spec = OptionalSpecialization {
            component: "canvas".to_owned(),
            profile: make_profile(BTreeSet::from(["canvas.draw".to_owned()]), BTreeSet::new(), true),
            fallback: Fallback::Unspecialized,
        };
        let Ok(composed) = evaluate_on_platform(
            CompositionMode::Embed,
            &parent,
            &child,
            &[spec],
            &decl,
            &PROVIDER_REGISTRY,
        ) else {
            return Err(TestCaseError::fail("embed with Unspecialized fallback must succeed"));
        };
        prop_assert!(composed.outcome.is_isolated());
        prop_assert!(composed.outcome.unified.is_none());

        let declared = DeclaredSide {
            capabilities: declared_caps.clone(),
            components: BTreeSet::new(),
        };
        let scanned = ScannedSide {
            capabilities: declared_caps.clone(),
            certified,
        };
        let report = preflight_against_declaration(&declared, &scanned, &decl);

        let has_both = declared_caps.contains("fs.scoped")
            && declared_caps.contains("http.fetch")
            && plat_caps.contains("fs.scoped")
            && plat_caps.contains("http.fetch");
        if has_both {
            prop_assert_eq!(&report.disclosures, &vec![CompoundDisclosure::ScopedFsPlusHttp]);
        } else {
            prop_assert!(report.disclosures.is_empty());
        }

        // Disclosures alone must never make a certified, offered report fail.
        if certified && declared_caps.is_subset(&plat_caps) {
            prop_assert!(report.passes());
        }
    }

    #[test]
    fn preflight_against_declaration_matches_explicit_offered_side_and_is_sorted(
        plat_components in arb_subset(COMP_POOL),
        plat_caps in arb_subset(CAP_POOL),
        declared_caps in arb_subset(CAP_POOL),
        scanned_caps in arb_subset(CAP_POOL),
        declared_comps in arb_subset(COMP_POOL),
        certified in any::<bool>(),
    ) {
        let decl = make_platform(&plat_components, &plat_caps);
        let declared = DeclaredSide {
            capabilities: declared_caps.clone(),
            components: declared_comps,
        };
        let scanned = ScannedSide {
            capabilities: scanned_caps.clone(),
            certified,
        };

        let via_decl = preflight_against_declaration(&declared, &scanned, &decl);
        let via_offered = preflight(&declared, &scanned, &OfferedSide::from(&decl));
        prop_assert_eq!(&via_decl, &via_offered);

        // Disagreements are deterministically sorted and deduplicated.
        for pair in via_decl.disagreements.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        if !certified {
            prop_assert!(!via_decl.passes());
            prop_assert!(via_decl
                .disagreements
                .iter()
                .any(|d| d.kind == DisagreementKind::ScanUncertified));
        }
        if !scanned_caps.is_subset(&declared_caps) {
            prop_assert!(!via_decl.passes());
            prop_assert!(via_decl
                .disagreements
                .iter()
                .any(|d| d.kind == DisagreementKind::ScannedExceedsDeclared));
        }
    }
}
