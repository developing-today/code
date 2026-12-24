//! Cross-module property-based tests for `app_level` × `composition_purity` × `embed_coupling`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only generic name `Gemini`)
//! - Run UTC: 2026-12-24T05:01:38Z
//! - Run America/Chicago: 2026-12-23T23:01:38-06:00
//! - Seed: Gemini|2026-12-24T05:01:38Z|2026-12-23T23:01:38-06:00

use std::collections::BTreeSet;

use id_caps::app_level::{
    AppLevel, CapSource, DECLARED_LEVEL_UNCOVERED, InputClass, embed_levels, integrate_levels,
    source_of,
};
use id_caps::composition_purity::{CapabilityProfile, ISOLATION_BOUNDARY_VIOLATION};
use id_caps::embed_coupling::{CouplingDirection, EmbedChannel};
use proptest::prelude::*;

fn arb_input_class() -> impl Strategy<Value = InputClass> {
    prop_oneof![
        Just(InputClass::Declared),
        Just(InputClass::Journal),
        Just(InputClass::GraphSnapshot),
        Just(InputClass::ExternalCaptures),
        Just(InputClass::PhaseRecords),
    ]
}

fn arb_app_level() -> impl Strategy<Value = AppLevel> {
    (
        proptest::collection::btree_set(arb_input_class(), 0..=5),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(classes, outward, certified)| AppLevel {
            classes,
            outward,
            certified,
        })
}

fn arb_direction() -> impl Strategy<Value = CouplingDirection> {
    prop_oneof![
        Just(CouplingDirection::HostToChild),
        Just(CouplingDirection::ChildToHost),
        Just(CouplingDirection::Both),
    ]
}

proptest! {
    #[test]
    fn app_level_union_is_commutative_associative_and_idempotent(
        a in arb_app_level(),
        b in arb_app_level(),
        c in arb_app_level(),
    ) {
        prop_assert_eq!(a.union(&a), a.clone());
        prop_assert_eq!(a.union(&b), b.union(&a));
        prop_assert_eq!(a.union(&b).union(&c), a.union(&b.union(&c)));
        prop_assert_eq!(integrate_levels(&a, &b), a.union(&b));

        // Certified pure is the identity element for certified levels.
        let pure = AppLevel::pure();
        prop_assert_eq!(pure.rank(), Some(0));
        prop_assert_eq!(a.union(&pure), a);
    }

    #[test]
    fn app_level_covers_requires_certification_and_subset_containment(
        declared in arb_app_level(),
        derived in arb_app_level(),
    ) {
        let covers = declared.covers(&derived);
        if !derived.certified {
            prop_assert!(!covers);
            prop_assert_eq!(derived.rank(), None);
        } else {
            let expected = derived.classes.is_subset(&declared.classes)
                && (!derived.outward || declared.outward);
            prop_assert_eq!(covers, expected);
            prop_assert!(derived.rank().is_some());
        }
    }

    #[test]
    fn embed_levels_preserves_host_and_slot_certification_without_tainting(
        host in arb_app_level(),
        slots in proptest::collection::vec(arb_app_level(), 0..6),
    ) {
        let expected_all_cert = host.certified && slots.iter().all(|s| s.certified);
        let expected_len = 1 + slots.len();
        let host_rank = host.rank();

        let embedded = embed_levels(host, slots);
        let ranks = embedded.rank_vector();
        prop_assert_eq!(ranks.len(), expected_len);
        prop_assert_eq!(ranks[0], host_rank);
        prop_assert_eq!(embedded.all_certified(), expected_all_cert);
    }

    #[test]
    fn embed_channel_and_direction_carry_host_data_semantics(
        name in "[a-z0-9._-]{1,24}",
        direction in arb_direction(),
    ) {
        let ch = EmbedChannel::new(&name, direction);
        prop_assert_eq!(ch.name, name);
        prop_assert_eq!(ch.direction, direction);
        prop_assert_eq!(
            direction.carries_host_data(),
            matches!(direction, CouplingDirection::HostToChild | CouplingDirection::Both)
        );
    }
}

#[test]
fn pure_capability_profile_and_constants_are_consistent() {
    let empty = CapabilityProfile::empty_pure();
    assert!(empty.is_pure());
    assert!(empty.all().is_empty());
    assert_eq!(empty.upsert(&empty), empty);
    assert_eq!(source_of("Key"), CapSource::Pure);
    assert_eq!(CapSource::Pure.input_class(), None);
    assert_eq!(CapSource::WorldLocal.input_class(), Some(InputClass::Journal));
    assert!(!DECLARED_LEVEL_UNCOVERED.is_empty());
    assert!(!ISOLATION_BOUNDARY_VIOLATION.is_empty());
    let _empty_set: BTreeSet<String> = BTreeSet::new();
}
