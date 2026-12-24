//! Cross-module property-based tests for the `world_caps/purity` x `composition_purity` x `app_level` seam.
//!
//! Run telemetry:
//! - Model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): `2026-12-23T18:51:16Z`
//! - Timestamp (`America/Chicago`): `2026-12-23T12:51:16-06:00`
//! - Seed: `Gemini|2026-12-23T18:51:16Z|2026-12-23T12:51:16-06:00`

use std::collections::BTreeSet;

use id_caps::app_level::{AppLevel, InputClass, embed_levels, integrate_levels};
use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, evaluate, evaluate_dual_vector, profile_purity_level,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel, catalog_names};
use proptest::prelude::*;

const ALL_INPUT_CLASSES: [InputClass; 5] = [
    InputClass::Declared,
    InputClass::Journal,
    InputClass::GraphSnapshot,
    InputClass::ExternalCaptures,
    InputClass::PhaseRecords,
];

fn app_level_strategy() -> impl Strategy<Value = AppLevel> {
    (
        prop::collection::vec(0..ALL_INPUT_CLASSES.len(), 0..=5),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(indices, outward, certified)| {
            let classes = indices
                .into_iter()
                .map(|idx| ALL_INPUT_CLASSES[idx])
                .collect::<BTreeSet<_>>();
            AppLevel {
                classes,
                outward,
                certified,
            }
        })
}

fn catalog_subset_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    let names: Vec<String> = catalog_names().iter().map(|s| (*s).to_owned()).collect();
    let count = names.len().max(1);
    prop::collection::vec(0..count, 0..=6).prop_map(move |indices| {
        let mut set = BTreeSet::new();
        for idx in indices {
            if let Some(name) = names.get(idx) {
                set.insert(name.clone());
            }
        }
        set
    })
}

proptest! {
    #[test]
    fn prop_app_level_union_join_homomorphism_to_purity_level(
        a in app_level_strategy(),
        b in app_level_strategy(),
    ) {
        let combined = a.union(&b);
        prop_assert_eq!(integrate_levels(&a, &b), combined.clone());

        let lhs = PurityLevel::from_app_level(&combined);
        let rhs = PurityLevel::from_app_level(&a).join(PurityLevel::from_app_level(&b));
        prop_assert_eq!(lhs, rhs);

        if combined.certified {
            prop_assert!(combined.covers(&a));
            prop_assert!(combined.covers(&b));
            prop_assert!(lhs.is_certified());
        } else {
            prop_assert!(!lhs.is_certified());
        }
    }

    #[test]
    fn prop_embed_vs_integrate_composition_isolation(
        parent_names in catalog_subset_strategy(),
        child_names in catalog_subset_strategy(),
    ) {
        let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_names);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);

        let embedded = evaluate(CompositionMode::Embed, &parent, &child, &PROVIDER_REGISTRY);
        prop_assert!(!embedded.allow_direct_ipc);
        prop_assert!(embedded.unified.is_none());
        prop_assert_eq!(embedded.parent_effective, parent.clone());
        prop_assert_eq!(embedded.child_effective, child.clone());

        let integrated = evaluate(
            CompositionMode::Integrate,
            &parent,
            &child,
            &PROVIDER_REGISTRY,
        );
        prop_assert!(integrated.allow_direct_ipc);
        prop_assert_eq!(integrated.unified, Some(parent.upsert(&child)));
    }

    #[test]
    fn prop_dual_vector_integrate_matches_purity_join(
        parent_names in catalog_subset_strategy(),
        child_names in catalog_subset_strategy(),
    ) {
        let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_names);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);
        let empty_shared = BTreeSet::new();

        let parent_level = profile_purity_level(&parent, &PROVIDER_REGISTRY);
        let child_level = profile_purity_level(&child, &PROVIDER_REGISTRY);
        let expected_join = parent_level.join(child_level);

        let vec_integrate = evaluate_dual_vector(
            CompositionMode::Integrate,
            &parent,
            &child,
            &empty_shared,
            &PROVIDER_REGISTRY,
        );
        prop_assert_eq!(vec_integrate.envelope_level, expected_join);
        prop_assert_eq!(vec_integrate.self_level, expected_join);

        let vec_embed = evaluate_dual_vector(
            CompositionMode::Embed,
            &parent,
            &child,
            &empty_shared,
            &PROVIDER_REGISTRY,
        );
        prop_assert!(vec_embed.envelope_level.ordinal() >= vec_embed.self_level.ordinal());
    }

    #[test]
    fn prop_embed_levels_rank_vector_and_certification(
        host in app_level_strategy(),
        slots in prop::collection::vec(app_level_strategy(), 0..=4),
    ) {
        let expected_len = 1 + slots.len();
        let expected_certified = host.certified && slots.iter().all(|s| s.certified);
        let embedded = embed_levels(host, slots);

        prop_assert_eq!(embedded.rank_vector().len(), expected_len);
        prop_assert_eq!(embedded.all_certified(), expected_certified);
        prop_assert!(AppLevel::pure().certified);
        prop_assert_eq!(AppLevel::pure().rank(), Some(0));
    }
}
