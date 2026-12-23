#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_caps::app_level` (`#20785`, `#18744`, `#4403`).
//!
//! Covers `AppLevel::union` / `integrate_levels` bounded join-semilattice laws,
//! `AppLevel::covers` and `check_declared` exact iff refusal invariants,
//! `embed_levels` / `EmbedLevels` containment invariants, `derive_level`
//! uncertified fail-closed folding, and `DeclaredLevel` / `AppLevel` serde
//! round-trips with `deny_unknown_fields`.

use std::collections::BTreeSet;

use id_caps::app_level::{
    AppLevel, DECLARED_LEVEL_UNCOVERED, DeclaredLevel, InputClass, check_declared, derive_level,
    embed_levels, integrate_levels, source_of,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn input_class_strategy() -> impl Strategy<Value = InputClass> {
    prop_oneof![
        Just(InputClass::Declared),
        Just(InputClass::Journal),
        Just(InputClass::GraphSnapshot),
        Just(InputClass::ExternalCaptures),
        Just(InputClass::PhaseRecords),
    ]
}

fn classes_strategy() -> impl Strategy<Value = BTreeSet<InputClass>> {
    prop::collection::btree_set(input_class_strategy(), 0..=5)
}

fn app_level_strategy() -> impl Strategy<Value = AppLevel> {
    (classes_strategy(), any::<bool>(), any::<bool>()).prop_map(
        |(classes, outward, certified)| AppLevel {
            classes,
            outward,
            certified,
        },
    )
}

fn declared_level_strategy() -> impl Strategy<Value = DeclaredLevel> {
    (classes_strategy(), any::<bool>()).prop_map(|(classes, outward)| DeclaredLevel {
        classes,
        outward,
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// `AppLevel::union` / `integrate_levels` forms a commutative, associative,
    /// idempotent join-semilattice with `AppLevel::pure()` as identity, AND-based
    /// certification absorption, and monotonic rank on certified operands.
    #[test]
    fn prop_app_level_union_semilattice_laws(
        a in app_level_strategy(),
        b in app_level_strategy(),
        c in app_level_strategy(),
    ) {
        let ab = integrate_levels(&a, &b);
        let ba = integrate_levels(&b, &a);
        prop_assert_eq!(&ab, &ba);

        let ab_c = integrate_levels(&ab, &c);
        let a_bc = integrate_levels(&a, &integrate_levels(&b, &c));
        prop_assert_eq!(&ab_c, &a_bc);

        prop_assert_eq!(a.union(&a), a.clone());
        prop_assert_eq!(a.union(&AppLevel::pure()), a.clone());
        prop_assert_eq!(AppLevel::pure().union(&a), a.clone());

        prop_assert_eq!(ab.certified, a.certified && b.certified);
        prop_assert_eq!(ab.outward, a.outward || b.outward);
        if ab.certified {
            let r_ab = ab.rank().unwrap();
            prop_assert!(r_ab >= a.rank().unwrap());
            prop_assert!(r_ab >= b.rank().unwrap());
        } else {
            prop_assert_eq!(ab.rank(), None);
        }
    }

    /// `check_declared` succeeds iff `derived.certified`, `derived.classes` is a
    /// subset of `declared.classes`, and `derived.outward` implies `declared.outward`.
    /// On refusal, `LevelRefusal` reports exact missing classes, outward flag, and
    /// `DECLARED_LEVEL_UNCOVERED`.
    #[test]
    fn prop_check_declared_exact_iff_oracle(
        declared in declared_level_strategy(),
        derived in app_level_strategy(),
    ) {
        let expected_ok = derived.certified
            && derived.classes.is_subset(&declared.classes)
            && (!derived.outward || declared.outward);

        prop_assert_eq!(declared.as_level().covers(&derived), expected_ok);

        match check_declared(&declared, &derived) {
            Ok(()) => {
                prop_assert!(expected_ok);
            }
            Err(refusal) => {
                prop_assert!(!expected_ok);
                prop_assert_eq!(refusal.code, DECLARED_LEVEL_UNCOVERED);
                prop_assert_eq!(refusal.uncertified, !derived.certified);
                let expected_missing: BTreeSet<InputClass> = derived
                    .classes
                    .difference(&declared.classes)
                    .copied()
                    .collect();
                prop_assert_eq!(&refusal.missing, &expected_missing);
                prop_assert_eq!(refusal.missing_outward, derived.outward && !declared.outward);
                let rendered = refusal.to_string();
                prop_assert!(rendered.starts_with(DECLARED_LEVEL_UNCOVERED));
                if refusal.uncertified {
                    prop_assert!(rendered.contains("uncertified"));
                }
                if refusal.missing_outward {
                    prop_assert!(rendered.contains("outward"));
                }
            }
        }
    }

    /// `embed_levels` keeps host and slot levels separate (containment, never union):
    /// `rank_vector` preserves exact order and an uncertified slot never taints the host.
    #[test]
    fn prop_embed_levels_containment_invariants(
        host in app_level_strategy(),
        slots in prop::collection::vec(app_level_strategy(), 0..=8),
    ) {
        let expected_all_cert = host.certified && slots.iter().all(|s| s.certified);
        let expected_ranks: Vec<Option<u8>> = std::iter::once(host.rank())
            .chain(slots.iter().map(AppLevel::rank))
            .collect();
        let host_rank = host.rank();
        let slot_count = slots.len();

        let embedded = embed_levels(host, slots);
        prop_assert_eq!(embedded.all_certified(), expected_all_cert);
        prop_assert_eq!(embedded.rank_vector(), expected_ranks);
        prop_assert_eq!(embedded.rank_vector().len(), 1 + slot_count);
        prop_assert_eq!(embedded.rank_vector().first().copied().flatten(), host_rank);
    }

    /// `DeclaredLevel` and `AppLevel` round-trip losslessly through JSON and TOML,
    /// `DeclaredLevel` rejects unknown fields, and `derive_level` folds uncertified
    /// `UsedCaps` sets while remaining fail-closed (`certified == false`, `rank() == None`).
    #[test]
    fn prop_serde_roundtrip_and_derive_level_fail_closed(
        declared in declared_level_strategy(),
        level in app_level_strategy(),
        cap_names in prop::collection::btree_set(
            prop_oneof![
                Just("Screen".to_owned()),
                Just("kv.get".to_owned()),
                Just("loc.position".to_owned()),
                Just("http.fetch".to_owned()),
                Just("ipc.call".to_owned()),
                Just("notify".to_owned()),
            ],
            0..=6,
        ),
    ) {
        let decl_json = serde_json::to_string(&declared).unwrap();
        let decl_back: DeclaredLevel = serde_json::from_str(&decl_json).unwrap();
        prop_assert_eq!(&declared, &decl_back);

        let decl_toml = toml::to_string(&declared).unwrap();
        let decl_toml_back: DeclaredLevel = toml::from_str(&decl_toml).unwrap();
        prop_assert_eq!(&declared, &decl_toml_back);

        let unknown_json = r#"{"classes":[],"outward":false,"extra_field":true}"#;
        prop_assert!(serde_json::from_str::<DeclaredLevel>(unknown_json).is_err());

        let lvl_json = serde_json::to_string(&level).unwrap();
        let lvl_back: AppLevel = serde_json::from_str(&lvl_json).unwrap();
        prop_assert_eq!(&level, &lvl_back);

        let used = UsedCaps::new(
            cap_names.clone(),
            false,
            BTreeSet::from(["main.program".to_owned()]),
            false,
            BTreeSet::new(),
        )
        .unwrap();
        let derived = derive_level(&used, &PROVIDER_REGISTRY);
        prop_assert!(!derived.certified);
        prop_assert_eq!(derived.rank(), None);
        for name in &cap_names {
            if let Some(cls) = source_of(name).input_class() {
                prop_assert!(derived.classes.contains(&cls));
            }
        }
    }
}
