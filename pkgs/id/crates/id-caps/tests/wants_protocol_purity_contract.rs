//! Contract tests for `WANTS_PROTOCOL.md` section 4b: provider purity
//! classification (`world_caps::purity`), catalog-wide purity completeness,
//! `PurityLevel` lattice & wire serialization, `AppLevel` projection, and
//! fail-closed `derive_purity_level` invariants.
//!
//! Refs #20792, #20785, #28216.

use std::collections::BTreeSet;

use id_caps::app_level::{AppLevel, InputClass};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{
    CLIENT_CATALOG_ENTRIES, ImpurityKind, PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY,
    PurityClass, PurityLevel, UNKNOWN_CAP_USAGE_KEY, derive_purity_level,
    min_purity_level_for_known_provider,
};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

/// The test-only provider name (production `world_caps::TEST_PROVIDER_NAME`,
/// gated behind the `test-provider` feature; value pinned by catalog.rs).
const TEST_PROVIDER_NAME: &str = "RegistryProbe";
#[test]
fn every_production_and_client_provider_has_known_purity_and_registry_parity() {
    for entry in PRODUCTION_CATALOG_ENTRIES
        .iter()
        .chain(CLIENT_CATALOG_ENTRIES.iter())
    {
        let purity = entry.purity();
        assert_ne!(
            purity,
            PurityClass::Impure(ImpurityKind::Unknown),
            "registered provider '{}' must not fall through to ImpurityKind::Unknown",
            entry.name
        );
        assert_eq!(
            PROVIDER_REGISTRY.purity_for_name(entry.name),
            purity,
            "registry purity mismatch for '{}'",
            entry.name
        );

        let level = entry.min_purity_level();
        assert_eq!(
            level,
            min_purity_level_for_known_provider(entry.name),
            "min_purity_level mismatch for '{}'",
            entry.name
        );
        assert_eq!(
            PROVIDER_REGISTRY.min_purity_level_for_name(entry.name),
            level,
            "registry min_purity_level mismatch for '{}'",
            entry.name
        );
        assert_eq!(
            purity.is_pure(),
            level == PurityLevel::L1Pure,
            "PurityClass::Pure must correspond 1-to-1 with PurityLevel::L1Pure for '{}'",
            entry.name
        );
    }
}

#[test]
fn unregistered_wildcard_unknown_and_probe_names_fail_closed() {
    for fail_closed_name in [
        TEST_PROVIDER_NAME,
        "*",
        UNKNOWN_CAP_USAGE_KEY,
        "",
        "nonexistent.provider",
        "loc.*",
        "client.unknown",
    ] {
        assert_eq!(
            PROVIDER_REGISTRY.purity_for_name(fail_closed_name),
            PurityClass::Impure(ImpurityKind::Unknown),
            "expected Unknown impurity for '{fail_closed_name}'"
        );
        assert_eq!(
            PROVIDER_REGISTRY.min_purity_level_for_name(fail_closed_name),
            PurityLevel::UnscopedImpure,
            "expected UnscopedImpure for '{fail_closed_name}'"
        );
        assert_eq!(
            min_purity_level_for_known_provider(fail_closed_name),
            PurityLevel::UnscopedImpure,
            "expected UnscopedImpure from known-provider lookup for '{fail_closed_name}'"
        );
    }
}

#[test]
fn representative_providers_match_declared_purity_tiers() {
    let cases = [
        ("Key", PurityClass::Pure, PurityLevel::L1Pure),
        ("layout.self", PurityClass::Pure, PurityLevel::L1Pure),
        ("embed.slot", PurityClass::Pure, PurityLevel::L1Pure),
        (
            "time.now",
            PurityClass::Impure(ImpurityKind::Nondeterministic),
            PurityLevel::L3JournalPure,
        ),
        (
            "random.u64",
            PurityClass::Impure(ImpurityKind::Nondeterministic),
            PurityLevel::L3JournalPure,
        ),
        (
            "device.info",
            PurityClass::Impure(ImpurityKind::AmbientRead),
            PurityLevel::L3JournalPure,
        ),
        (
            "kv.get",
            PurityClass::Impure(ImpurityKind::AmbientRead),
            PurityLevel::L4GraphContained,
        ),
        (
            "kv.set",
            PurityClass::Impure(ImpurityKind::StateWrite),
            PurityLevel::L4GraphContained,
        ),
        (
            "ipc.call",
            PurityClass::Impure(ImpurityKind::CrossAppBridge),
            PurityLevel::L4GraphContained,
        ),
        (
            "portal.send",
            PurityClass::Impure(ImpurityKind::CrossAppBridge),
            PurityLevel::L4GraphContained,
        ),
        (
            "http.fetch",
            PurityClass::Impure(ImpurityKind::ExternalIo),
            PurityLevel::L5FetchImpure,
        ),
        (
            "loc.position",
            PurityClass::Impure(ImpurityKind::AmbientRead),
            PurityLevel::UnscopedImpure,
        ),
        (
            "speech.capture",
            PurityClass::Impure(ImpurityKind::AmbientRead),
            PurityLevel::UnscopedImpure,
        ),
        (
            "client.file.read",
            PurityClass::Impure(ImpurityKind::AmbientRead),
            PurityLevel::UnscopedImpure,
        ),
        (
            "client.notify",
            PurityClass::Impure(ImpurityKind::ExternalIo),
            PurityLevel::UnscopedImpure,
        ),
        (
            "exec.python",
            PurityClass::Impure(ImpurityKind::ExternalIo),
            PurityLevel::UnscopedImpure,
        ),
        (
            "AudioOut",
            PurityClass::Impure(ImpurityKind::ExternalIo),
            PurityLevel::UnscopedImpure,
        ),
        (
            "terminal.sandboxed",
            PurityClass::Impure(ImpurityKind::ExternalIo),
            PurityLevel::L4GraphContained,
        ),
        (
            "terminal.direct",
            PurityClass::Impure(ImpurityKind::CrossAppBridge),
            PurityLevel::UnscopedImpure,
        ),
    ];

    for (name, expected_class, expected_level) in cases {
        assert_eq!(
            PROVIDER_REGISTRY.purity_for_name(name),
            expected_class,
            "unexpected PurityClass for '{name}'"
        );
        assert_eq!(
            PROVIDER_REGISTRY.min_purity_level_for_name(name),
            expected_level,
            "unexpected PurityLevel for '{name}'"
        );
    }
}

#[test]
fn purity_level_display_and_serde_wire_roundtrip() -> Result<(), String> {
    let cases = [
        (PurityLevel::L1Pure, 1_u8, "pure", true),
        (
            PurityLevel::L2ReproducibleWithDeps,
            2_u8,
            "reproducible_with_deps",
            true,
        ),
        (PurityLevel::L3JournalPure, 3_u8, "journal_pure", true),
        (PurityLevel::L4GraphContained, 4_u8, "graph_contained", true),
        (PurityLevel::L5FetchImpure, 5_u8, "fetch_impure", true),
        (
            PurityLevel::L6GathererPipeline,
            6_u8,
            "gatherer_pipeline",
            true,
        ),
        (PurityLevel::UnscopedImpure, 7_u8, "unscoped_impure", false),
    ];

    for (level, expected_ord, expected_wire, expected_certified) in cases {
        assert_eq!(level.ordinal(), expected_ord);
        assert_eq!(level.wire_name(), expected_wire);
        assert_eq!(level.to_string(), expected_wire);
        assert_eq!(level.is_certified(), expected_certified);
        assert_eq!(PurityLevel::from_wire_name(expected_wire), Some(level));

        let json = serde_json::to_string(&level)
            .map_err(|err| format!("failed to serialize {expected_wire}: {err}"))?;
        assert_eq!(json, format!("\"{expected_wire}\""));

        let parsed: PurityLevel = serde_json::from_str(&json)
            .map_err(|err| format!("failed to deserialize {json}: {err}"))?;
        assert_eq!(parsed, level);
    }

    assert_eq!(
        PurityLevel::from_wire_name("impure"),
        Some(PurityLevel::UnscopedImpure)
    );
    assert_eq!(PurityLevel::from_wire_name("L1Pure"), None);
    assert_eq!(PurityLevel::from_wire_name(""), None);

    Ok(())
}

#[test]
fn purity_level_from_app_level_maps_input_classes_outward_and_uncertified() {
    let uncertified = AppLevel {
        classes: BTreeSet::new(),
        outward: false,
        certified: false,
    };
    assert_eq!(
        PurityLevel::from_app_level(&uncertified),
        PurityLevel::UnscopedImpure
    );

    assert_eq!(
        PurityLevel::from_app_level(&AppLevel::pure()),
        PurityLevel::L1Pure
    );

    let pure_outward = AppLevel {
        classes: BTreeSet::new(),
        outward: true,
        certified: true,
    };
    assert_eq!(
        PurityLevel::from_app_level(&pure_outward),
        PurityLevel::L4GraphContained
    );

    let class_cases = [
        (
            InputClass::Declared,
            PurityLevel::L2ReproducibleWithDeps,
            PurityLevel::L4GraphContained,
        ),
        (
            InputClass::Journal,
            PurityLevel::L3JournalPure,
            PurityLevel::L4GraphContained,
        ),
        (
            InputClass::GraphSnapshot,
            PurityLevel::L4GraphContained,
            PurityLevel::L4GraphContained,
        ),
        (
            InputClass::ExternalCaptures,
            PurityLevel::L5FetchImpure,
            PurityLevel::L5FetchImpure,
        ),
        (
            InputClass::PhaseRecords,
            PurityLevel::L6GathererPipeline,
            PurityLevel::L6GathererPipeline,
        ),
    ];

    for (class, expected_inward, expected_outward) in class_cases {
        let inward = AppLevel {
            classes: BTreeSet::from([class]),
            outward: false,
            certified: true,
        };
        assert_eq!(PurityLevel::from_app_level(&inward), expected_inward);

        let outward = AppLevel {
            classes: BTreeSet::from([class]),
            outward: true,
            certified: true,
        };
        assert_eq!(PurityLevel::from_app_level(&outward), expected_outward);
    }
}

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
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

fn arb_input_class() -> impl Strategy<Value = InputClass> {
    prop_oneof![
        Just(InputClass::Declared),
        Just(InputClass::Journal),
        Just(InputClass::GraphSnapshot),
        Just(InputClass::ExternalCaptures),
        Just(InputClass::PhaseRecords),
    ]
}

fn arb_catalog_name() -> impl Strategy<Value = String> {
    (0..PRODUCTION_CATALOG_ENTRIES.len())
        .prop_map(|idx| PRODUCTION_CATALOG_ENTRIES[idx].name.to_owned())
}

proptest! {
    #[test]
    fn purity_level_join_satisfies_bounded_semilattice_laws(
        a in arb_purity_level(),
        b in arb_purity_level(),
        c in arb_purity_level(),
    ) {
        prop_assert_eq!(a.join(a), a);
        prop_assert_eq!(a.join(b), b.join(a));
        prop_assert_eq!(a.join(b).join(c), a.join(b.join(c)));
        prop_assert_eq!(a.join(PurityLevel::L1Pure), a);
        prop_assert_eq!(a.join(PurityLevel::UnscopedImpure), PurityLevel::UnscopedImpure);
        prop_assert_eq!(a.join(b), std::cmp::max(a, b));
    }

    #[test]
    fn from_app_level_is_monotone_in_input_classes_and_outward_flag(
        classes_a in prop::collection::btree_set(arb_input_class(), 0..5),
        extra in prop::collection::btree_set(arb_input_class(), 0..5),
        outward_a in any::<bool>(),
        add_outward in any::<bool>(),
    ) {
        let mut classes_b = classes_a.clone();
        classes_b.extend(extra);
        let outward_b = outward_a || add_outward;

        let app_a = AppLevel {
            classes: classes_a,
            outward: outward_a,
            certified: true,
        };
        let app_b = AppLevel {
            classes: classes_b,
            outward: outward_b,
            certified: true,
        };

        let level_a = PurityLevel::from_app_level(&app_a);
        let level_b = PurityLevel::from_app_level(&app_b);
        prop_assert!(level_a <= level_b);
        prop_assert!(level_a.is_certified());
        prop_assert!(level_b.is_certified());
    }

    #[test]
    fn uncertified_used_caps_always_fail_closed_to_unscoped_impure(
        used in prop::collection::btree_set(arb_catalog_name(), 0..6),
    ) {
        let Ok(record) = UsedCaps::new(
            used,
            false,
            BTreeSet::from(["Main.main".to_owned()]),
            false,
            BTreeSet::new(),
        ) else {
            return Err(TestCaseError::fail("UsedCaps::new failed for uncertified record"));
        };
        prop_assert_eq!(
            derive_purity_level(&record, &PROVIDER_REGISTRY),
            PurityLevel::UnscopedImpure
        );
    }
}
