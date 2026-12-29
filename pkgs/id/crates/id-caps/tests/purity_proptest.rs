#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_caps::world_caps::purity` (`#18744`).

use std::collections::BTreeSet;

use id_caps::app_level::{AppLevel, InputClass};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{
    ImpurityKind, PROVIDER_REGISTRY, PurityClass, PurityLevel, UNKNOWN_CAP_USAGE_KEY,
    WANTS_VERSION, derive_purity_level, min_purity_level_for_known_provider,
};
use proptest::prelude::*;

const ALL_LEVELS: [PurityLevel; 7] = [
    PurityLevel::L1Pure,
    PurityLevel::L2ReproducibleWithDeps,
    PurityLevel::L3JournalPure,
    PurityLevel::L4GraphContained,
    PurityLevel::L5FetchImpure,
    PurityLevel::L6GathererPipeline,
    PurityLevel::UnscopedImpure,
];

const ALL_INPUT_CLASSES: [InputClass; 5] = [
    InputClass::Declared,
    InputClass::Journal,
    InputClass::GraphSnapshot,
    InputClass::ExternalCaptures,
    InputClass::PhaseRecords,
];

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    proptest::sample::select(ALL_LEVELS.to_vec())
}

fn arb_input_class_set() -> impl Strategy<Value = BTreeSet<InputClass>> {
    proptest::collection::vec(proptest::sample::select(ALL_INPUT_CLASSES.to_vec()), 0..=5)
        .prop_map(|v| v.into_iter().collect())
}

fn catalog_names() -> Vec<String> {
    PROVIDER_REGISTRY
        .ordered_names()
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn arb_catalog_subset() -> impl Strategy<Value = BTreeSet<String>> {
    proptest::collection::vec(proptest::sample::select(catalog_names()), 0..=10)
        .prop_map(|v| v.into_iter().collect())
}

fn make_certified_used_caps(used: &BTreeSet<String>) -> UsedCaps {
    let record = serde_json::json!({
        "v": WANTS_VERSION,
        "subject": "proptest-world",
        "used": used.iter().collect::<Vec<_>>(),
        "certified": true,
        "entry_points": ["Main.main"],
        "scope": "whole-world"
    });
    let (_, caps) = UsedCaps::parse_record(&record.to_string()).expect("valid certified record");
    caps
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// `PurityLevel::join` satisfies all bounded-join-semilattice laws and
    /// agrees with `Ord` and `ordinal()`.
    #[test]
    fn purity_level_lattice_laws_and_order_agreement(
        a in arb_purity_level(),
        b in arb_purity_level(),
        c in arb_purity_level(),
    ) {
        // Associativity, commutativity, idempotence.
        prop_assert_eq!(a.join(b.join(c)), a.join(b).join(c));
        prop_assert_eq!(a.join(b), b.join(a));
        prop_assert_eq!(a.join(a), a);

        // Identity (bottom) and absorbing top.
        prop_assert_eq!(a.join(PurityLevel::L1Pure), a);
        prop_assert_eq!(a.join(PurityLevel::UnscopedImpure), PurityLevel::UnscopedImpure);

        // Order, ordinal, and join agreement.
        prop_assert_eq!(a <= b, a.ordinal() <= b.ordinal());
        prop_assert_eq!(a <= b, a.join(b) == b);
        prop_assert_eq!(a.is_certified(), a != PurityLevel::UnscopedImpure);
    }

    /// Wire name, `Display`, `from_wire_name`, legacy `"impure"` alias, and
    /// serde JSON round-trips are exact.
    #[test]
    fn purity_level_wire_and_json_roundtrip(level in arb_purity_level()) {
        let wire = level.wire_name();
        prop_assert_eq!(level.to_string(), wire);
        prop_assert_eq!(PurityLevel::from_wire_name(wire), Some(level));

        let json = serde_json::to_string(&level).expect("serialize");
        prop_assert_eq!(json.clone(), format!("\"{wire}\""));
        let back: PurityLevel = serde_json::from_str(&json).expect("deserialize");
        prop_assert_eq!(back, level);

        // Legacy projection boundaries.
        let legacy = level.to_legacy_class();
        prop_assert_eq!(legacy.is_pure(), level == PurityLevel::L1Pure);
        prop_assert_eq!(
            legacy.impurity_kind() == Some(ImpurityKind::Unknown),
            level == PurityLevel::UnscopedImpure
        );
    }

    /// Arbitrary unknown wire names fail closed to `None` in `from_wire_name`.
    #[test]
    fn purity_level_rejects_unknown_wire_names(s in "[a-z0-9_-]{1,24}") {
        let known = [
            "pure",
            "reproducible_with_deps",
            "journal_pure",
            "graph_contained",
            "fetch_impure",
            "gatherer_pipeline",
            "unscoped_impure",
            "impure",
        ];
        if !known.contains(&s.as_str()) {
            prop_assert_eq!(PurityLevel::from_wire_name(&s), None);
        }
    }

    /// `PurityLevel::from_app_level` fails closed when uncertified, floors at
    /// `L4GraphContained` when `outward == true`, and is monotone under adding
    /// input classes.
    #[test]
    fn from_app_level_monotonicity_and_fail_closed(
        base_classes in arb_input_class_set(),
        extra_classes in arb_input_class_set(),
        outward in any::<bool>(),
        certified in any::<bool>(),
    ) {
        let a = AppLevel {
            classes: base_classes.clone(),
            outward,
            certified,
        };
        let lvl_a = PurityLevel::from_app_level(&a);

        if !certified {
            prop_assert_eq!(lvl_a, PurityLevel::UnscopedImpure);
        } else {
            prop_assert!(lvl_a.is_certified());
            if outward {
                prop_assert!(lvl_a >= PurityLevel::L4GraphContained);
            }
            let mut superset = base_classes;
            superset.extend(extra_classes);
            let b = AppLevel {
                classes: superset,
                outward,
                certified: true,
            };
            let lvl_b = PurityLevel::from_app_level(&b);
            prop_assert!(lvl_a <= lvl_b);
        }
    }

    /// Any unregistered name fails closed in both `ProviderRegistry` lookups
    /// and `min_purity_level_for_known_provider`.
    #[test]
    fn unregistered_names_fail_closed(name in "unregistered\\.[a-z0-9_.]{1,20}") {
        prop_assert_eq!(
            PROVIDER_REGISTRY.purity_for_name(&name),
            PurityClass::Impure(ImpurityKind::Unknown)
        );
        prop_assert_eq!(
            PROVIDER_REGISTRY.min_purity_level_for_name(&name),
            PurityLevel::UnscopedImpure
        );
        prop_assert_eq!(
            min_purity_level_for_known_provider(&name),
            PurityLevel::UnscopedImpure
        );
    }

    /// `derive_purity_level` is a join-homomorphism over certified capability
    /// sets and always fails closed to `UnscopedImpure` when uncertified.
    #[test]
    fn derive_purity_level_homomorphism_and_uncertified_fail_closed(
        set_a in arb_catalog_subset(),
        set_b in arb_catalog_subset(),
        include_unknown_marker in any::<bool>(),
    ) {
        let caps_a = make_certified_used_caps(&set_a);
        let caps_b = make_certified_used_caps(&set_b);
        let union: BTreeSet<String> = set_a.union(&set_b).cloned().collect();
        let caps_union = make_certified_used_caps(&union);

        let lvl_a = derive_purity_level(&caps_a, &PROVIDER_REGISTRY);
        let lvl_b = derive_purity_level(&caps_b, &PROVIDER_REGISTRY);
        let lvl_union = derive_purity_level(&caps_union, &PROVIDER_REGISTRY);

        prop_assert_eq!(lvl_union, lvl_a.join(lvl_b));

        // Uncertified scan must fail closed even for empty or pure sets.
        let mut uncert_set = set_a;
        if include_unknown_marker {
            uncert_set.insert(UNKNOWN_CAP_USAGE_KEY.to_owned());
        }
        let uncert_caps = UsedCaps::new(
            uncert_set,
            false,
            BTreeSet::from(["Main.main".to_owned()]),
            false,
            BTreeSet::new(),
        )
        .expect("uncertified UsedCaps::new");
        prop_assert_eq!(
            derive_purity_level(&uncert_caps, &PROVIDER_REGISTRY),
            PurityLevel::UnscopedImpure
        );
    }
}

#[test]
fn provider_registry_pure_and_l1pure_are_bijective() {
    for manifest in PROVIDER_REGISTRY.entries() {
        assert_eq!(
            manifest.purity().is_pure(),
            manifest.min_purity_level() == PurityLevel::L1Pure,
            "purity/level mismatch for provider {}",
            manifest.name
        );
    }
    assert_eq!(
        PurityLevel::from_wire_name("impure"),
        Some(PurityLevel::UnscopedImpure)
    );
}
