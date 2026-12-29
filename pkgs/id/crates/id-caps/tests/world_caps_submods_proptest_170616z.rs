//! Property-based tests for `world_caps` submodules (`client.rs`, `purity.rs`, `catalog.rs`).
//!
//! Run telemetry: `Gemini` | `2026-12-23T17:06:16Z` (`2026-12-23T11:06:16-06:00`).

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_MANIFEST,
    CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_MANIFEST, CLIENT_NOTIFY_NAME, CLIENT_PROVIDER_NAMESPACE,
    DefaultCeiling, ImpurityKind, MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES,
    PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, ProviderSide, PurityClass, PurityLevel,
    default_ceiling_names, min_purity_level_for_known_provider,
};
use proptest::prelude::*;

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

fn arb_unknown_cap_name() -> impl Strategy<Value = String> {
    "[a-z]{1,6}\\.[a-z]{1,6}\\.[0-9]{1,4}".prop_map(|s| format!("unregistered.{s}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn purity_level_lattice_laws_and_wire_roundtrip(
        a in arb_purity_level(),
        b in arb_purity_level(),
        c in arb_purity_level(),
    ) {
        // Semilattice laws: commutativity, associativity, idempotence, identity, absorbing top.
        prop_assert_eq!(a.join(b), b.join(a));
        prop_assert_eq!(a.join(b).join(c), a.join(b.join(c)));
        prop_assert_eq!(a.join(a), a);
        prop_assert_eq!(a.join(PurityLevel::L1Pure), a);
        prop_assert_eq!(a.join(PurityLevel::UnscopedImpure), PurityLevel::UnscopedImpure);

        // Ordinal monotonicity with join and Ord.
        prop_assert_eq!(a.join(b).ordinal(), a.ordinal().max(b.ordinal()));
        prop_assert_eq!(a.cmp(&b), a.ordinal().cmp(&b.ordinal()));

        // Wire name and serde JSON round-trips.
        prop_assert_eq!(PurityLevel::from_wire_name(a.wire_name()), Some(a));
        prop_assert_eq!(a.is_certified(), a != PurityLevel::UnscopedImpure);

        let Ok(encoded) = serde_json::to_string(&a) else {
            prop_assert!(false, "PurityLevel serialization failed");
            return Ok(());
        };
        let Ok(decoded) = serde_json::from_str::<PurityLevel>(&encoded) else {
            prop_assert!(false, "PurityLevel deserialization failed");
            return Ok(());
        };
        prop_assert_eq!(decoded, a);
    }

    #[test]
    fn purity_class_projection_and_json_roundtrip(level in arb_purity_level()) {
        let legacy = level.to_legacy_class();
        prop_assert_eq!(legacy.is_pure(), level == PurityLevel::L1Pure);
        prop_assert_eq!(legacy.impurity_kind().is_none(), legacy.is_pure());
        if level == PurityLevel::UnscopedImpure {
            prop_assert_eq!(legacy, PurityClass::Impure(ImpurityKind::Unknown));
        }

        let Ok(encoded) = serde_json::to_string(&legacy) else {
            prop_assert!(false, "PurityClass serialization failed");
            return Ok(());
        };
        let Ok(decoded) = serde_json::from_str::<PurityClass>(&encoded) else {
            prop_assert!(false, "PurityClass deserialization failed");
            return Ok(());
        };
        prop_assert_eq!(decoded, legacy);
    }

    #[test]
    fn unregistered_provider_names_fail_closed(name in arb_unknown_cap_name()) {
        prop_assert!(PROVIDER_REGISTRY.get(&name).is_none());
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
        prop_assert_eq!(PurityLevel::from_wire_name(&name), None);
    }

    #[test]
    fn catalog_and_client_segment_invariants(idx in 0usize..CATALOG_ENTRIES.len()) {
        let manifest = &CATALOG_ENTRIES[idx];
        prop_assert_eq!(manifest.side_contract_violation(), None);
        prop_assert!(PROVIDER_REGISTRY.get(manifest.name).is_some());
        prop_assert_eq!(
            PROVIDER_REGISTRY.purity_for_name(manifest.name),
            manifest.purity()
        );
        prop_assert_eq!(
            PROVIDER_REGISTRY.min_purity_level_for_name(manifest.name),
            manifest.min_purity_level()
        );

        let prod_len = PRODUCTION_CATALOG_ENTRIES.len();
        let client_len = CLIENT_CATALOG_ENTRIES.len();
        prop_assert!(prod_len + client_len <= CATALOG_ENTRIES.len());

        if idx < prod_len {
            prop_assert_eq!(CATALOG_ENTRIES[idx].name, PRODUCTION_CATALOG_ENTRIES[idx].name);
            prop_assert_eq!(CATALOG_ENTRIES[idx].name, CATALOG[idx]);
        } else if idx < prod_len + client_len {
            let client_manifest = &CLIENT_CATALOG_ENTRIES[idx - prod_len];
            prop_assert_eq!(manifest.name, client_manifest.name);
            prop_assert!(manifest.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
            prop_assert_eq!(manifest.side, ProviderSide::Client);
            prop_assert_eq!(manifest.default_ceiling, DefaultCeiling::Excluded);
            prop_assert!(!default_ceiling_names().contains(manifest.name));
            prop_assert!(!CATALOG.contains(&manifest.name));
        }
    }
}

#[test]
fn client_constants_and_catalog_uniqueness_hold() {
    assert_eq!(CLIENT_FILE_READ_MANIFEST.name, CLIENT_FILE_READ_NAME);
    assert_eq!(CLIENT_NOTIFY_MANIFEST.name, CLIENT_NOTIFY_NAME);
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1_024);

    let mut seen = BTreeSet::new();
    for entry in CATALOG_ENTRIES {
        assert!(seen.insert(entry.name), "duplicate catalog entry");
    }
    assert_eq!(seen.len(), CATALOG_ENTRIES.len());
}
