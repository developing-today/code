//! Contract tests locking Section 4 (`Production Catalog`, lines 252-375) of
//! `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` against `id_caps::world_caps`
//! registry lookup and structural purity classification:
//! - Every entry in `PRODUCTION_CATALOG_ENTRIES` (97) and
//!   `CLIENT_CATALOG_ENTRIES` (2) resolves via `PROVIDER_REGISTRY` and carries
//!   an explicit non-`Unknown` `PurityClass`
//! - Unregistered names, wildcard `"*"`, and `UNKNOWN_CAP_USAGE_KEY` fail
//!   closed as `PurityClass::Impure(ImpurityKind::Unknown)`
//! - `PurityLevel` preserves its total lattice order from `L1Pure` to
//!   `UnscopedImpure`.

use id_caps::world_caps::{
    CLIENT_CATALOG_ENTRIES, ImpurityKind, PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY,
    PurityClass, PurityLevel, UNKNOWN_CAP_USAGE_KEY,
};

#[test]
fn section4_all_production_and_client_entries_have_explicit_purity_and_lookup() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);

    for entry in PRODUCTION_CATALOG_ENTRIES
        .iter()
        .chain(CLIENT_CATALOG_ENTRIES.iter())
    {
        let resolved = PROVIDER_REGISTRY.get(entry.name);
        assert!(resolved.is_some(), "catalog entry must resolve in registry");
        if let Some(manifest) = resolved {
            assert_eq!(manifest.name, entry.name);
            assert_eq!(manifest.kind, entry.kind);
            assert_eq!(manifest.side, entry.side);
            assert_eq!(manifest.default_ceiling, entry.default_ceiling);
        }

        let purity = entry.purity();
        assert_ne!(
            purity,
            PurityClass::Impure(ImpurityKind::Unknown),
            "production and client providers must not classify as Unknown"
        );
        assert_eq!(PROVIDER_REGISTRY.purity_for_name(entry.name), purity);
    }
}

#[test]
fn section4_unregistered_and_unknown_capabilities_fail_closed_in_registry() {
    for unknown_name in [
        "",
        "*",
        UNKNOWN_CAP_USAGE_KEY,
        "nonexistent.capability",
        "client.unregistered",
    ] {
        assert!(PROVIDER_REGISTRY.get(unknown_name).is_none());
        let purity = PROVIDER_REGISTRY.purity_for_name(unknown_name);
        assert_eq!(purity, PurityClass::Impure(ImpurityKind::Unknown));
        assert!(!purity.is_pure());
        assert_eq!(purity.impurity_kind(), Some(ImpurityKind::Unknown));
    }
}

#[test]
fn section4_purity_level_lattice_order_is_strictly_increasing() {
    let levels = [
        PurityLevel::L1Pure,
        PurityLevel::L2ReproducibleWithDeps,
        PurityLevel::L3JournalPure,
        PurityLevel::L4GraphContained,
        PurityLevel::L5FetchImpure,
        PurityLevel::L6GathererPipeline,
        PurityLevel::UnscopedImpure,
    ];
    for window in levels.windows(2) {
        assert!(window[0] < window[1]);
    }
}
