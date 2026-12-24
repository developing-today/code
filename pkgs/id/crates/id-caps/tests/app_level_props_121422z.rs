//! Property-based tests for `id_caps::app_level` purity-level lattice,
//! coverage semantics, embedding containment, serde contracts, and fail-closed
//! derivation.

use std::collections::BTreeSet;

use id_caps::app_level::{
    AppLevel, CapSource, DECLARED_LEVEL_UNCOVERED, DeclaredLevel, EmbedLevels, InputClass,
    check_declared, derive_level, embed_levels, integrate_levels, source_of,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const ALL_INPUT_CLASSES: [InputClass; 5] = [
    InputClass::Declared,
    InputClass::Journal,
    InputClass::GraphSnapshot,
    InputClass::ExternalCaptures,
    InputClass::PhaseRecords,
];

fn arb_input_class() -> impl Strategy<Value = InputClass> {
    prop::sample::select(ALL_INPUT_CLASSES.to_vec())
}

fn arb_classes() -> impl Strategy<Value = BTreeSet<InputClass>> {
    prop::collection::btree_set(arb_input_class(), 0..=5)
}

fn arb_app_level() -> impl Strategy<Value = AppLevel> {
    (arb_classes(), any::<bool>(), any::<bool>()).prop_map(|(classes, outward, certified)| {
        AppLevel {
            classes,
            outward,
            certified,
        }
    })
}

fn arb_declared_level() -> impl Strategy<Value = DeclaredLevel> {
    (arb_classes(), any::<bool>()).prop_map(|(classes, outward)| DeclaredLevel { classes, outward })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_union_and_integrate_form_bounded_join_semilattice(
        a in arb_app_level(),
        b in arb_app_level(),
        c in arb_app_level(),
    ) {
        let ab = a.union(&b);
        let ba = b.union(&a);
        prop_assert_eq!(&ab, &ba);
        prop_assert_eq!(&ab, &integrate_levels(&a, &b));

        let ab_c = ab.union(&c);
        let a_bc = a.union(&b.union(&c));
        prop_assert_eq!(ab_c, a_bc);

        prop_assert_eq!(a.union(&a), a.clone());

        let pure = AppLevel::pure();
        prop_assert_eq!(a.union(&pure), a.clone());
        prop_assert_eq!(pure.union(&a), a.clone());

        prop_assert_eq!(ab.outward, a.outward || b.outward);
        prop_assert_eq!(ab.certified, a.certified && b.certified);
    }

    #[test]
    fn prop_covers_and_check_declared_fail_closed_and_ignore_rank(
        declared in arb_declared_level(),
        derived in arb_app_level(),
    ) {
        let declared_level = declared.as_level();
        prop_assert!(declared_level.certified);
        prop_assert_eq!(derived.covers(&derived), derived.certified);

        let expected_ok = derived.certified
            && derived.classes.is_subset(&declared.classes)
            && (!derived.outward || declared.outward);
        prop_assert_eq!(declared_level.covers(&derived), expected_ok);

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
            }
        }
    }

    #[test]
    fn prop_rank_does_not_imply_coverage(
        lower_idx in 0usize..4usize,
        higher_delta in 1usize..5usize,
    ) {
        let higher_idx = (lower_idx + higher_delta).min(ALL_INPUT_CLASSES.len() - 1);
        if higher_idx <= lower_idx {
            return Ok(());
        }
        let lower = ALL_INPUT_CLASSES[lower_idx];
        let higher = ALL_INPUT_CLASSES[higher_idx];
        prop_assert!(lower.rank() < higher.rank());

        let declared = DeclaredLevel {
            classes: BTreeSet::from([higher]),
            outward: false,
        };
        let derived = AppLevel {
            classes: BTreeSet::from([lower]),
            outward: false,
            certified: true,
        };
        prop_assert!(!declared.as_level().covers(&derived));
        prop_assert!(check_declared(&declared, &derived).is_err());
    }

    #[test]
    fn prop_embed_levels_preserves_host_and_slots_without_union(
        host in arb_app_level(),
        slots in prop::collection::vec(arb_app_level(), 0..=8),
    ) {
        let embedded = embed_levels(host.clone(), slots.clone());
        prop_assert_eq!(&embedded.host, &host);
        prop_assert_eq!(&embedded.slots, &slots);

        let ranks = embedded.rank_vector();
        prop_assert_eq!(ranks.len(), 1 + slots.len());
        prop_assert_eq!(ranks[0], host.rank());
        for (slot, rank) in slots.iter().zip(ranks.iter().skip(1)) {
            prop_assert_eq!(*rank, slot.rank());
            if slot.certified {
                let expected = slot.classes.iter().map(|c| c.rank()).max().unwrap_or(0);
                prop_assert_eq!(*rank, Some(expected));
            } else {
                prop_assert_eq!(*rank, None);
            }
        }

        let expected_all_cert = host.certified && slots.iter().all(|s| s.certified);
        prop_assert_eq!(embedded.all_certified(), expected_all_cert);

        let json_res = serde_json::to_string(&embedded);
        prop_assert!(json_res.is_ok());
        if let Ok(json) = json_res {
            let parsed: Result<EmbedLevels, _> = serde_json::from_str(&json);
            prop_assert_eq!(parsed.ok(), Some(embedded));
        }
    }

    #[test]
    fn prop_declared_level_serde_roundtrip_and_unknown_field_rejection(
        declared in arb_declared_level(),
        extra_key in "[a-z][a-z0-9_]{1,12}",
    ) {
        let json_res = serde_json::to_string(&declared);
        prop_assert!(json_res.is_ok());
        if let Ok(json) = json_res {
            let back: Result<DeclaredLevel, _> = serde_json::from_str(&json);
            prop_assert_eq!(back.ok(), Some(declared));
        }

        if extra_key != "classes" && extra_key != "outward" {
            let bad_json = format!(r#"{{"{}": true}}"#, extra_key);
            let parsed: Result<DeclaredLevel, _> = serde_json::from_str(&bad_json);
            prop_assert!(parsed.is_err());
        }
    }

    #[test]
    fn prop_unknown_names_and_uncertified_used_caps_fail_closed(
        raw in "[a-z]{3,8}\\.[a-z]{3,8}\\.unknown_121422z",
        declared in arb_declared_level(),
    ) {
        prop_assert_eq!(source_of(&raw), CapSource::Unknown);
        prop_assert_eq!(CapSource::Unknown.input_class(), None);

        let used_res = UsedCaps::new(
            BTreeSet::from([raw]),
            false,
            BTreeSet::new(),
            false,
            BTreeSet::new(),
        );
        // Current contract: UsedCaps::new validates names against the
        // catalog at construction, so an unknown name is refused here
        // (fail closed at construction, not only at derive time).
        prop_assert!(used_res.is_err());
        if let Ok(used) = used_res {
            let derived = derive_level(&used, &PROVIDER_REGISTRY);
            prop_assert!(!derived.certified);
            prop_assert_eq!(derived.rank(), None);
            prop_assert!(!declared.as_level().covers(&derived));
            prop_assert!(check_declared(&declared, &derived).is_err());
        }
    }
}
