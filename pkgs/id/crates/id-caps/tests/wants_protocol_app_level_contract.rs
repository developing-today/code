//! Contract tests for `id_caps::app_level` (`CapSource`, `InputClass`,
//! `AppLevel`, `EmbedLevels`, `DeclaredLevel`, `LevelRefusal`, `source_of`,
//! `derive_level`, `check_declared`, `embed_levels`, `integrate_levels`)
//! verifying the app purity-level lattice and declaration coverage contract
//! against `WANTS_PROTOCOL.md`.
//!
//! Refs #20792, #20785, #28216.

use std::collections::BTreeSet;

use id_caps::app_level::{
    AppLevel, CapSource, DECLARED_LEVEL_UNCOVERED, DeclaredLevel, EmbedLevels, InputClass,
    LevelRefusal, check_declared, derive_level, embed_levels, integrate_levels, source_of,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{
    CLIENT_CATALOG_ENTRIES, PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, ProviderRegistry,
    PurityClass, UNKNOWN_CAP_USAGE_KEY,
};
use proptest::prelude::*;

const fn assert_is_std_error<E: std::error::Error>(_: &E) {}

fn make_level(classes: &[InputClass], outward: bool, certified: bool) -> AppLevel {
    AppLevel {
        classes: classes.iter().copied().collect(),
        outward,
        certified,
    }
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

#[test]
fn input_class_ranks_ordering_and_serde_snake_case_roundtrip() {
    let all = [
        (InputClass::Declared, 1_u8, "\"declared\""),
        (InputClass::Journal, 2_u8, "\"journal\""),
        (InputClass::GraphSnapshot, 3_u8, "\"graph_snapshot\""),
        (InputClass::ExternalCaptures, 4_u8, "\"external_captures\""),
        (InputClass::PhaseRecords, 5_u8, "\"phase_records\""),
    ];

    for (class, expected_rank, expected_json) in all {
        assert_eq!(class.rank(), expected_rank);
        let encoded = serde_json::to_string(&class);
        assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            assert_eq!(json, expected_json);
            let decoded: Result<InputClass, _> = serde_json::from_str(&json);
            assert_eq!(decoded.ok(), Some(class));
        }
    }

    for pair in all.windows(2) {
        assert!(pair[0].0 < pair[1].0);
        assert!(pair[0].1 < pair[1].1);
    }
}

#[test]
fn cap_source_input_class_mapping_and_serde_roundtrip() {
    let cases = [
        (CapSource::Pure, None, "\"pure\""),
        (
            CapSource::WorldLocal,
            Some(InputClass::Journal),
            "\"world_local\"",
        ),
        (
            CapSource::ClientDevice,
            Some(InputClass::ExternalCaptures),
            "\"client_device\"",
        ),
        (
            CapSource::External,
            Some(InputClass::ExternalCaptures),
            "\"external\"",
        ),
        (
            CapSource::OtherApp,
            Some(InputClass::PhaseRecords),
            "\"other_app\"",
        ),
        (CapSource::Outward, None, "\"outward\""),
        (CapSource::Unknown, None, "\"unknown\""),
    ];

    for (source, expected_class, expected_json) in cases {
        assert_eq!(source.input_class(), expected_class);
        let encoded = serde_json::to_string(&source);
        assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            assert_eq!(json, expected_json);
            let decoded: Result<CapSource, _> = serde_json::from_str(&json);
            assert_eq!(decoded.ok(), Some(source));
        }
    }
}

#[test]
fn source_of_matches_provider_registry_purity_for_all_catalog_entries() {
    for entry in PRODUCTION_CATALOG_ENTRIES
        .iter()
        .chain(CLIENT_CATALOG_ENTRIES.iter())
    {
        let source = source_of(entry.name);
        assert_ne!(source, CapSource::Unknown);
        let is_pure_in_registry = matches!(
            PROVIDER_REGISTRY.purity_for_name(entry.name),
            PurityClass::Pure
        );
        assert_eq!(source == CapSource::Pure, is_pure_in_registry);
    }

    assert_eq!(source_of("*"), CapSource::Unknown);
    assert_eq!(source_of(UNKNOWN_CAP_USAGE_KEY), CapSource::Unknown);
    assert_eq!(source_of("unregistered.capability"), CapSource::Unknown);
}

#[test]
fn app_level_pure_default_rank_and_coverage_semantics() {
    let pure = AppLevel::pure();
    assert!(pure.certified);
    assert!(!pure.outward);
    assert!(pure.classes.is_empty());
    assert_eq!(pure.rank(), Some(0));

    // Default AppLevel is uncertified and fails closed with rank None.
    let default_level = AppLevel::default();
    assert!(!default_level.certified);
    assert!(!default_level.outward);
    assert!(default_level.classes.is_empty());
    assert_eq!(default_level.rank(), None);

    // Equal ranks do not imply coverage when input classes differ.
    let derived = make_level(
        &[InputClass::GraphSnapshot, InputClass::ExternalCaptures],
        false,
        true,
    );
    let fetch_only = make_level(&[InputClass::ExternalCaptures], false, true);
    assert_eq!(derived.rank(), Some(4));
    assert_eq!(fetch_only.rank(), Some(4));
    assert!(!fetch_only.covers(&derived));
    assert!(derived.covers(&fetch_only));

    // Uncertified derived level is never covered, even by all classes + outward.
    let all_classes = make_level(
        &[
            InputClass::Declared,
            InputClass::Journal,
            InputClass::GraphSnapshot,
            InputClass::ExternalCaptures,
            InputClass::PhaseRecords,
        ],
        true,
        true,
    );
    let uncertified = make_level(&[InputClass::Journal], false, false);
    assert!(!all_classes.covers(&uncertified));
}

#[test]
fn embed_levels_preserves_host_and_slot_isolation_and_serde_roundtrip() {
    let host = make_level(&[InputClass::Journal], false, true);
    let pure_slot = AppLevel::pure();
    let uncertified_slot = make_level(&[InputClass::ExternalCaptures], true, false);

    let embedded = embed_levels(host.clone(), vec![pure_slot, uncertified_slot]);
    assert_eq!(embedded.host, host);
    assert_eq!(embedded.rank_vector(), vec![Some(2), Some(0), None]);
    assert!(!embedded.all_certified());

    let encoded = serde_json::to_string(&embedded);
    assert!(encoded.is_ok());
    if let Ok(json) = encoded {
        let decoded: Result<EmbedLevels, _> = serde_json::from_str(&json);
        assert_eq!(decoded.ok(), Some(embedded));
    }
}

#[test]
fn integrate_levels_matches_app_level_union() {
    let a = make_level(&[InputClass::Declared, InputClass::Journal], false, true);
    let b = make_level(&[InputClass::PhaseRecords], true, true);

    let integrated = integrate_levels(&a, &b);
    assert_eq!(integrated, a.union(&b));
    assert_eq!(
        integrated.classes,
        BTreeSet::from([
            InputClass::Declared,
            InputClass::Journal,
            InputClass::PhaseRecords,
        ])
    );
    assert!(integrated.outward);
    assert!(integrated.certified);
    assert_eq!(integrated.rank(), Some(5));
}

#[test]
fn declared_level_toml_contract_and_level_refusal_display() {
    let parsed: Result<DeclaredLevel, _> =
        toml::from_str("classes = [\"journal\", \"external_captures\"]\noutward = true");
    assert!(parsed.is_ok());
    if let Ok(declared) = parsed {
        assert_eq!(
            declared.classes,
            BTreeSet::from([InputClass::Journal, InputClass::ExternalCaptures])
        );
        assert!(declared.outward);
        assert_eq!(declared.as_level().rank(), Some(4));
        assert!(declared.as_level().certified);
    }

    let empty: Result<DeclaredLevel, _> = toml::from_str("");
    assert_eq!(empty.ok(), Some(DeclaredLevel::default()));

    // Unknown keys and invalid class names must be rejected.
    assert!(toml::from_str::<DeclaredLevel>("rank = 2").is_err());
    assert!(toml::from_str::<DeclaredLevel>("classes = [\"unknown\"]").is_err());

    let derived = make_level(
        &[InputClass::Journal, InputClass::ExternalCaptures],
        true,
        true,
    );
    let declared = DeclaredLevel {
        classes: BTreeSet::from([InputClass::Journal]),
        outward: false,
    };
    let expected = LevelRefusal {
        code: DECLARED_LEVEL_UNCOVERED,
        uncertified: false,
        missing: BTreeSet::from([InputClass::ExternalCaptures]),
        missing_outward: true,
    };
    assert_is_std_error(&expected);
    assert_eq!(check_declared(&declared, &derived), Err(expected.clone()));
    assert_eq!(
        format!("{expected}"),
        "declared_level_uncovered: undeclared input classes [external_captures] undeclared outward effects"
    );
}

#[test]
fn derive_level_fails_closed_for_uncertified_used_caps_and_empty_registry() {
    let used_res = UsedCaps::new(
        BTreeSet::from(["kv.get".to_owned(), "notify".to_owned()]),
        false,
        BTreeSet::from(["main.program".to_owned()]),
        false,
        BTreeSet::new(),
    );
    assert!(used_res.is_ok());
    if let Ok(used) = used_res {
        let derived = derive_level(&used, &PROVIDER_REGISTRY);
        assert!(!derived.certified);
        assert_eq!(derived.rank(), None);
        assert!(derived.classes.contains(&InputClass::Journal));
        assert!(derived.outward);

        let empty_reg = ProviderRegistry::new(&[]);
        let derived_empty = derive_level(&used, &empty_reg);
        assert!(!derived_empty.certified);
        assert!(derived_empty.classes.is_empty());
        assert!(!derived_empty.outward);

        let refusal = check_declared(&DeclaredLevel::default(), &derived);
        assert!(refusal.is_err());
        if let Err(err) = refusal {
            assert_eq!(err.code, DECLARED_LEVEL_UNCOVERED);
            assert!(err.uncertified);
            assert!(format!("{err}").contains("uncertified"));
        }
    }
}

proptest! {
    #[test]
    fn prop_union_is_commutative_idempotent_and_covers_certified_operands(
        a_classes in prop::collection::btree_set(input_class_strategy(), 0..=5),
        b_classes in prop::collection::btree_set(input_class_strategy(), 0..=5),
        a_outward in any::<bool>(),
        b_outward in any::<bool>(),
        a_certified in any::<bool>(),
        b_certified in any::<bool>(),
    ) {
        let a = AppLevel {
            classes: a_classes,
            outward: a_outward,
            certified: a_certified,
        };
        let b = AppLevel {
            classes: b_classes,
            outward: b_outward,
            certified: b_certified,
        };

        let ab = a.union(&b);
        let ba = b.union(&a);
        prop_assert_eq!(&ab, &ba);
        prop_assert_eq!(a.union(&a), a.clone());
        prop_assert_eq!(ab.outward, a.outward || b.outward);
        prop_assert_eq!(ab.certified, a.certified && b.certified);

        if a.certified && b.certified {
            prop_assert!(ab.covers(&a));
            prop_assert!(ab.covers(&b));
        }
    }

    #[test]
    fn prop_check_declared_matches_covers_and_reports_exact_missing_delta(
        decl_classes in prop::collection::btree_set(input_class_strategy(), 0..=5),
        decl_outward in any::<bool>(),
        der_classes in prop::collection::btree_set(input_class_strategy(), 0..=5),
        der_outward in any::<bool>(),
        der_certified in any::<bool>(),
    ) {
        let declared = DeclaredLevel {
            classes: decl_classes,
            outward: decl_outward,
        };
        let derived = AppLevel {
            classes: der_classes,
            outward: der_outward,
            certified: der_certified,
        };

        let expected_ok = declared.as_level().covers(&derived);
        match check_declared(&declared, &derived) {
            Ok(()) => {
                prop_assert!(expected_ok);
            }
            Err(refusal) => {
                prop_assert!(!expected_ok);
                prop_assert_eq!(refusal.code, DECLARED_LEVEL_UNCOVERED);
                prop_assert_eq!(refusal.uncertified, !derived.certified);
                prop_assert_eq!(refusal.missing_outward, derived.outward && !declared.outward);
                let expected_missing: BTreeSet<InputClass> = derived
                    .classes
                    .difference(&declared.classes)
                    .copied()
                    .collect();
                prop_assert_eq!(refusal.missing, expected_missing);
            }
        }
    }
}
