#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for [`id_caps::world_caps`] purity classification
//! (`src/world_caps/purity.rs`).
//!
//! Covers `PurityLevel` bounded join-semilattice axioms, wire/serde round-trips,
//! `PurityClass` / `ImpurityKind` helpers and legacy projections, `AppLevel`
//! projection monotonicity and uncertified fail-closed behavior, catalog
//! consistency, and `derive_purity_level` fail-closed guarantees
//! (`IDEA-0451`, `IDEA-0615`, `#18744`).

use std::collections::BTreeSet;

use id_caps::app_level::{AppLevel, InputClass};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{
    ImpurityKind, PROVIDER_REGISTRY, PurityClass, PurityLevel, derive_purity_level,
    min_purity_level_for_known_provider,
};
use proptest::prelude::*;

fn purity_level_strategy() -> impl Strategy<Value = PurityLevel> {
    prop_oneof![
        Just(PurityLevel::L1Pure),
        Just(PurityLevel::L2ReproducibleWithDeps),
        Just(PurityLevel::L3JournalPure),
        Just(PurityLevel::L4GraphContained),
        Just(PurityLevel::L5FetchImpure),
        Just(PurityLevel::L6GathererPipeline),
        Just(PurityLevel::UnscopedImpure),
    ]
}

fn impurity_kind_strategy() -> impl Strategy<Value = ImpurityKind> {
    prop_oneof![
        Just(ImpurityKind::Nondeterministic),
        Just(ImpurityKind::AmbientRead),
        Just(ImpurityKind::StateWrite),
        Just(ImpurityKind::ExternalIo),
        Just(ImpurityKind::CrossAppBridge),
        Just(ImpurityKind::Unknown),
    ]
}

fn purity_class_strategy() -> impl Strategy<Value = PurityClass> {
    prop_oneof![
        Just(PurityClass::Pure),
        impurity_kind_strategy().prop_map(PurityClass::Impure),
    ]
}

fn input_class_strategy() -> impl Strategy<Value = InputClass> {
    prop_oneof![
        Just(InputClass::Declared),
        Just(InputClass::Journal),
        Just(InputClass::GraphSnapshot),
        Just(InputClass::ExternalCaptures),
        Just(InputClass::PhaseRecords),
    ]
}

proptest! {
    #[test]
    fn purity_level_join_semilattice_axioms_and_ordinals(
        a in purity_level_strategy(),
        b in purity_level_strategy(),
        c in purity_level_strategy(),
    ) {
        // Idempotence, commutativity, associativity.
        prop_assert_eq!(a.join(a), a);
        prop_assert_eq!(a.join(b), b.join(a));
        prop_assert_eq!(a.join(b).join(c), a.join(b.join(c)));

        // Identity (L1Pure) and absorbing top (UnscopedImpure).
        prop_assert_eq!(a.join(PurityLevel::L1Pure), a);
        prop_assert_eq!(PurityLevel::L1Pure.join(a), a);
        prop_assert_eq!(a.join(PurityLevel::UnscopedImpure), PurityLevel::UnscopedImpure);
        prop_assert_eq!(PurityLevel::UnscopedImpure.join(a), PurityLevel::UnscopedImpure);

        // Consistency with Ord, ordinal(), and is_certified().
        prop_assert_eq!(a.join(b), a.max(b));
        prop_assert_eq!(a <= b, a.ordinal() <= b.ordinal());
        prop_assert!((1..=7).contains(&a.ordinal()));
        prop_assert_eq!(a.is_certified(), a != PurityLevel::UnscopedImpure);
    }

    #[test]
    fn purity_level_wire_name_display_and_serde_round_trip(
        level in purity_level_strategy(),
        unknown_wire in "[a-z_]{3,20}".prop_filter("not a valid wire name", |s| {
            !matches!(
                s.as_str(),
                "pure"
                    | "reproducible_with_deps"
                    | "journal_pure"
                    | "graph_contained"
                    | "fetch_impure"
                    | "gatherer_pipeline"
                    | "unscoped_impure"
                    | "impure"
            )
        }),
    ) {
        let wire = level.wire_name();
        prop_assert_eq!(PurityLevel::from_wire_name(wire), Some(level));
        prop_assert_eq!(format!("{level}"), wire);

        let json = serde_json::to_string(&level).unwrap();
        prop_assert_eq!(&json, &format!("\"{wire}\""));
        let decoded: PurityLevel = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, level);

        prop_assert_eq!(
            PurityLevel::from_wire_name("impure"),
            Some(PurityLevel::UnscopedImpure)
        );
        prop_assert_eq!(PurityLevel::from_wire_name(&unknown_wire), None);
    }

    #[test]
    fn purity_class_helpers_and_legacy_projection_invariants(
        class in purity_class_strategy(),
        level in purity_level_strategy(),
    ) {
        prop_assert_eq!(class.is_pure(), matches!(class, PurityClass::Pure));
        prop_assert_eq!(class.impurity_kind().is_none(), class.is_pure());

        let class_json = serde_json::to_string(&class).unwrap();
        let class_back: PurityClass = serde_json::from_str(&class_json).unwrap();
        prop_assert_eq!(class_back, class);

        let legacy = level.to_legacy_class();
        prop_assert_eq!(legacy.is_pure(), level == PurityLevel::L1Pure);
        if level == PurityLevel::UnscopedImpure {
            prop_assert_eq!(legacy, PurityClass::Impure(ImpurityKind::Unknown));
        }
    }

    #[test]
    fn from_app_level_monotonicity_and_uncertified_fail_closed(
        classes in prop::collection::btree_set(input_class_strategy(), 0..=5),
        extra_class in input_class_strategy(),
        outward in any::<bool>(),
        certified in any::<bool>(),
    ) {
        let app = AppLevel {
            classes: classes.clone(),
            outward,
            certified,
        };
        let derived = PurityLevel::from_app_level(&app);

        if !certified {
            prop_assert_eq!(derived, PurityLevel::UnscopedImpure);
        } else {
            prop_assert!(derived.is_certified());
            if outward {
                prop_assert!(derived >= PurityLevel::L4GraphContained);
            }

            // Adding an InputClass is monotonic.
            let mut more_classes = classes;
            more_classes.insert(extra_class);
            let wider = AppLevel {
                classes: more_classes,
                outward,
                certified: true,
            };
            prop_assert!(PurityLevel::from_app_level(&wider) >= derived);

            // Turning outward on is monotonic.
            let outward_app = AppLevel {
                classes: app.classes,
                outward: true,
                certified: true,
            };
            prop_assert!(PurityLevel::from_app_level(&outward_app) >= derived);
        }

        prop_assert_eq!(PurityLevel::from_app_level(&AppLevel::pure()), PurityLevel::L1Pure);
    }

    #[test]
    fn unknown_provider_names_always_fail_closed(
        stem in "[a-z][a-z0-9._-]{2,16}",
        sentinel in prop_oneof![
            Just("*"),
            Just("<unknown>"),
            Just("RegistryProbe"),
        ],
    ) {
        let bogus = format!("unregistered.{stem}");
        prop_assert_eq!(
            min_purity_level_for_known_provider(&bogus),
            PurityLevel::UnscopedImpure
        );
        prop_assert_eq!(
            PROVIDER_REGISTRY.purity_for_name(&bogus),
            PurityClass::Impure(ImpurityKind::Unknown)
        );
        prop_assert_eq!(
            PROVIDER_REGISTRY.min_purity_level_for_name(&bogus),
            PurityLevel::UnscopedImpure
        );

        prop_assert_eq!(
            min_purity_level_for_known_provider(sentinel),
            PurityLevel::UnscopedImpure
        );
        prop_assert_eq!(
            PROVIDER_REGISTRY.purity_for_name(sentinel),
            PurityClass::Impure(ImpurityKind::Unknown)
        );
        prop_assert_eq!(
            PROVIDER_REGISTRY.min_purity_level_for_name(sentinel),
            PurityLevel::UnscopedImpure
        );
    }

    #[test]
    fn derive_purity_level_uncertified_always_fails_closed(
        cap_subset in prop::collection::btree_set(
            prop_oneof![
                Just("Key".to_owned()),
                Just("Ui".to_owned()),
                Just("time.now".to_owned()),
                Just("kv.get".to_owned()),
                Just("http.fetch".to_owned()),
            ],
            0..=5
        ),
    ) {
        let entry_points = BTreeSet::from(["main".to_owned()]);
        let used = UsedCaps::new(cap_subset, false, entry_points, false, BTreeSet::new()).unwrap();
        prop_assert_eq!(
            derive_purity_level(&used, &PROVIDER_REGISTRY),
            PurityLevel::UnscopedImpure
        );
    }
}

#[test]
fn catalog_purity_and_min_purity_level_are_mutually_consistent() {
    for entry in PROVIDER_REGISTRY.entries() {
        let class = entry.purity();
        let level = entry.min_purity_level();
        assert_eq!(PROVIDER_REGISTRY.purity_for_name(entry.name), class);
        assert_eq!(
            PROVIDER_REGISTRY.min_purity_level_for_name(entry.name),
            level
        );
        assert_eq!(min_purity_level_for_known_provider(entry.name), level);
        assert_eq!(class.is_pure(), level == PurityLevel::L1Pure);
    }
}
