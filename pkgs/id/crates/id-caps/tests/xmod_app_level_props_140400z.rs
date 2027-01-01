//! Property-based tests for [`id_caps::app_level`] (Refs #18744).
//!
//! Verifies algebraic semilattice laws for [`AppLevel::union`], set-based
//! coverage and fail-closed certification for [`AppLevel::covers`] and
//! [`check_declared`], host/slot isolation for [`EmbedLevels`], total rank
//! ordering for [`InputClass`], fail-closed classification in [`source_of`],
//! and TOML/JSON serialization round-trips.

use std::collections::BTreeSet;

use id_caps::app_level::{
    AppLevel, CapSource, DECLARED_LEVEL_UNCOVERED, DeclaredLevel, InputClass, check_declared,
    embed_levels, integrate_levels, source_of,
};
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

fn cap_source_strategy() -> impl Strategy<Value = CapSource> {
    prop_oneof![
        Just(CapSource::Pure),
        Just(CapSource::WorldLocal),
        Just(CapSource::ClientDevice),
        Just(CapSource::External),
        Just(CapSource::OtherApp),
        Just(CapSource::Outward),
        Just(CapSource::Unknown),
    ]
}

fn class_set_strategy() -> impl Strategy<Value = BTreeSet<InputClass>> {
    prop::collection::btree_set(input_class_strategy(), 0..=5)
}

fn app_level_strategy() -> impl Strategy<Value = AppLevel> {
    (class_set_strategy(), any::<bool>(), any::<bool>()).prop_map(
        |(classes, outward, certified)| AppLevel {
            classes,
            outward,
            certified,
        },
    )
}

fn declared_level_strategy() -> impl Strategy<Value = DeclaredLevel> {
    (class_set_strategy(), any::<bool>())
        .prop_map(|(classes, outward)| DeclaredLevel { classes, outward })
}

proptest! {
    #[test]
    fn input_class_rank_is_bounded_and_matches_ord(
        a in input_class_strategy(),
        b in input_class_strategy(),
    ) {
        prop_assert!((1..=5).contains(&a.rank()));
        prop_assert!((1..=5).contains(&b.rank()));
        prop_assert_eq!(a.cmp(&b), a.rank().cmp(&b.rank()));
    }

    #[test]
    fn cap_source_input_class_mapping_is_consistent(src in cap_source_strategy()) {
        let expected = match src {
            CapSource::WorldLocal => Some(InputClass::Journal),
            CapSource::ClientDevice | CapSource::External => Some(InputClass::ExternalCaptures),
            CapSource::OtherApp => Some(InputClass::PhaseRecords),
            CapSource::Pure | CapSource::Outward | CapSource::Unknown => None,
        };
        prop_assert_eq!(src.input_class(), expected);
    }

    #[test]
    fn source_of_unknown_capability_names_fail_closed(suffix in "[a-z0-9._-]{0,32}") {
        let name = format!("xmod_unknown.{suffix}");
        let src = source_of(&name);
        prop_assert_eq!(src, CapSource::Unknown);
        prop_assert_eq!(src.input_class(), None);
    }

    #[test]
    fn app_level_rank_respects_certification_and_max_class(level in app_level_strategy()) {
        let expected = if level.certified {
            Some(
                level
                    .classes
                    .iter()
                    .map(|cls| cls.rank())
                    .max()
                    .unwrap_or(0),
            )
        } else {
            None
        };
        prop_assert_eq!(level.rank(), expected);
    }

    #[test]
    fn app_level_union_is_commutative_associative_idempotent_with_pure_identity(
        a in app_level_strategy(),
        b in app_level_strategy(),
        c in app_level_strategy(),
    ) {
        let ab = a.union(&b);
        let ba = b.union(&a);
        prop_assert_eq!(&ab, &ba);
        prop_assert_eq!(integrate_levels(&a, &b), ab.clone());

        prop_assert_eq!(ab.union(&c), a.union(&b.union(&c)));
        prop_assert_eq!(a.union(&a), a.clone());

        let pure = AppLevel::pure();
        prop_assert_eq!(a.union(&pure), a.clone());
        prop_assert_eq!(pure.union(&a), a.clone());

        prop_assert_eq!(ab.certified, a.certified && b.certified);
        prop_assert_eq!(ab.outward, a.outward || b.outward);
        prop_assert!(a.classes.is_subset(&ab.classes));
        prop_assert!(b.classes.is_subset(&ab.classes));
    }

    #[test]
    fn app_level_covers_is_set_based_and_fails_closed_on_uncertified(
        declared in app_level_strategy(),
        derived in app_level_strategy(),
    ) {
        let expected = derived.certified
            && derived.classes.is_subset(&declared.classes)
            && (!derived.outward || declared.outward);
        prop_assert_eq!(declared.covers(&derived), expected);
        if !derived.certified {
            prop_assert!(!declared.covers(&derived));
        }
    }

    #[test]
    fn check_declared_matches_covers_and_reports_exact_refusal(
        declared in declared_level_strategy(),
        derived in app_level_strategy(),
    ) {
        let expected_ok = declared.as_level().covers(&derived);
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
                let rendered = format!("{refusal}");
                prop_assert!(rendered.starts_with(DECLARED_LEVEL_UNCOVERED));
            }
        }
    }

    #[test]
    fn embed_levels_preserves_host_and_slot_isolation(
        host in app_level_strategy(),
        slots in prop::collection::vec(app_level_strategy(), 0..=6),
    ) {
        let embedded = embed_levels(host.clone(), slots.clone());
        prop_assert_eq!(&embedded.host, &host);
        prop_assert_eq!(&embedded.slots, &slots);

        let ranks = embedded.rank_vector();
        prop_assert_eq!(ranks.len(), 1 + slots.len());
        prop_assert_eq!(ranks.first().copied(), Some(host.rank()));
        for (slot, rank) in slots.iter().zip(ranks.iter().skip(1)) {
            prop_assert_eq!(*rank, slot.rank());
        }

        let expected_all_certified = host.certified && slots.iter().all(|slot| slot.certified);
        prop_assert_eq!(embedded.all_certified(), expected_all_certified);
    }

    #[test]
    fn declared_level_toml_roundtrip_and_unknown_field_rejected(
        declared in declared_level_strategy(),
    ) {
        let encoded_res = toml::to_string(&declared);
        prop_assert!(encoded_res.is_ok());
        if let Ok(encoded) = encoded_res {
            let decoded_res: Result<DeclaredLevel, _> = toml::from_str(&encoded);
            prop_assert_eq!(decoded_res.ok(), Some(declared));

            let with_unknown = format!("{encoded}\nunexpected_extra_field = true\n");
            let unknown_res: Result<DeclaredLevel, _> = toml::from_str(&with_unknown);
            prop_assert!(unknown_res.is_err());
        }
    }

    #[test]
    fn app_level_and_enums_json_roundtrip(
        level in app_level_strategy(),
        src in cap_source_strategy(),
        cls in input_class_strategy(),
    ) {
        if let Ok(s) = serde_json::to_string(&level) {
            let decoded: Result<AppLevel, _> = serde_json::from_str(&s);
            prop_assert_eq!(decoded.ok(), Some(level));
        } else {
            prop_assert!(false, "AppLevel JSON serialization failed");
        }

        if let Ok(s) = serde_json::to_string(&src) {
            let decoded: Result<CapSource, _> = serde_json::from_str(&s);
            prop_assert_eq!(decoded.ok(), Some(src));
        } else {
            prop_assert!(false, "CapSource JSON serialization failed");
        }

        if let Ok(s) = serde_json::to_string(&cls) {
            let decoded: Result<InputClass, _> = serde_json::from_str(&s);
            prop_assert_eq!(decoded.ok(), Some(cls));
        } else {
            prop_assert!(false, "InputClass JSON serialization failed");
        }
    }
}

#[test]
fn higher_display_rank_alone_never_covers_missing_lower_class() {
    let declared = DeclaredLevel {
        classes: BTreeSet::from([InputClass::PhaseRecords]),
        outward: false,
    };
    let derived = AppLevel {
        classes: BTreeSet::from([InputClass::Journal]),
        outward: false,
        certified: true,
    };
    assert!(declared.as_level().rank() > derived.rank());
    assert!(!declared.as_level().covers(&derived));
    let refusal = check_declared(&declared, &derived);
    assert!(matches!(
        refusal,
        Err(ref r)
            if r.code == DECLARED_LEVEL_UNCOVERED
                && !r.uncertified
                && !r.missing_outward
                && r.missing == BTreeSet::from([InputClass::Journal])
    ));
}
