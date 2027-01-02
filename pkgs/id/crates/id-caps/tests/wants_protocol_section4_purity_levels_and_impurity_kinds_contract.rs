//! Contract tests for `WANTS_PROTOCOL.md` Section 4 (Production Catalog
//! structural purity classification), pinning `PurityClass`, `ImpurityKind`,
//! and `PurityLevel` lattice invariants across `PRODUCTION_CATALOG_ENTRIES`,
//! wire-name round-trips, and fail-closed classification for unregistered,
//! wildcard, and dynamic capability names.

use id_caps::world_caps::{
    ImpurityKind, PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, PurityClass, PurityLevel,
};

#[test]
fn purity_level_wire_names_round_trip_and_respect_lattice_order() {
    let ordered = [
        (PurityLevel::L1Pure, "pure", true),
        (
            PurityLevel::L2ReproducibleWithDeps,
            "reproducible_with_deps",
            true,
        ),
        (PurityLevel::L3JournalPure, "journal_pure", true),
        (PurityLevel::L4GraphContained, "graph_contained", true),
        (PurityLevel::L5FetchImpure, "fetch_impure", true),
        (PurityLevel::L6GathererPipeline, "gatherer_pipeline", true),
        (PurityLevel::UnscopedImpure, "unscoped_impure", false),
    ];

    for (idx, &(level, wire, certified)) in ordered.iter().enumerate() {
        assert_eq!(level.wire_name(), wire);
        assert_eq!(PurityLevel::from_wire_name(wire), Some(level));
        assert_eq!(level.is_certified(), certified);
        assert_eq!(level.join(level), level);
        if idx > 0 {
            let prev = ordered[idx - 1].0;
            assert!(prev < level);
            assert!(prev.ordinal() < level.ordinal());
            assert_eq!(prev.join(level), level);
            assert_eq!(level.join(prev), level);
        }
    }
    assert!(PurityLevel::from_wire_name("not_a_level").is_none());
}

#[test]
fn every_production_catalog_entry_has_non_unknown_purity_and_registry_parity() {
    assert!(!PRODUCTION_CATALOG_ENTRIES.is_empty());
    for entry in PRODUCTION_CATALOG_ENTRIES {
        let purity = entry.purity();
        assert_ne!(
            purity,
            PurityClass::Impure(ImpurityKind::Unknown),
            "production provider {} must not fail closed as Unknown",
            entry.name
        );
        assert_eq!(
            purity.is_pure(),
            purity.impurity_kind().is_none(),
            "purity helper mismatch for {}",
            entry.name
        );
        assert_eq!(PROVIDER_REGISTRY.purity_for_name(entry.name), purity);
        assert_eq!(
            PROVIDER_REGISTRY.min_purity_level_for_name(entry.name),
            entry.min_purity_level()
        );
    }
}

#[test]
fn unregistered_wildcard_and_dynamic_names_fail_closed_as_unknown_and_unscoped() {
    for unknown in ["", "*", "<unknown>", "nonexistent.provider.v1"] {
        assert_eq!(
            PROVIDER_REGISTRY.purity_for_name(unknown),
            PurityClass::Impure(ImpurityKind::Unknown)
        );
        assert_eq!(
            PROVIDER_REGISTRY.min_purity_level_for_name(unknown),
            PurityLevel::UnscopedImpure
        );
    }
}
