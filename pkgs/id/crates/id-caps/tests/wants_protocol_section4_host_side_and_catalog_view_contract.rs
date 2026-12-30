//! Contract tests for `WANTS_PROTOCOL.md` §4 (`Production Catalog` — host-side namespace
//! invariant and legacy `CATALOG` view parity):
//! - Every `PRODUCTION_CATALOG_ENTRIES` manifest has `side == ProviderSide::Host`, does not
//!   start with `CLIENT_PROVIDER_NAMESPACE` (`"client."`), and has `side_contract_violation() == None`
//! - `CATALOG` matches `PRODUCTION_CATALOG_ENTRIES` 1-to-1 in length and exact name order
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{
    CATALOG, CLIENT_PROVIDER_NAMESPACE, PRODUCTION_CATALOG_ENTRIES, ProviderSide,
};

#[test]
fn production_catalog_entries_satisfy_host_side_contract() {
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");

    for entry in PRODUCTION_CATALOG_ENTRIES {
        assert_eq!(
            entry.side,
            ProviderSide::Host,
            "production entry {} must be host-side",
            entry.name
        );
        assert!(
            !entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE),
            "host production entry {} must not use client. namespace",
            entry.name
        );
        assert!(
            entry.side_contract_violation().is_none(),
            "production entry {} violated side contract",
            entry.name
        );
    }
}

#[test]
fn legacy_catalog_view_matches_production_catalog_entries_order() {
    assert_eq!(CATALOG.len(), PRODUCTION_CATALOG_ENTRIES.len());
    for (name, entry) in CATALOG.iter().zip(PRODUCTION_CATALOG_ENTRIES.iter()) {
        assert_eq!(*name, entry.name);
    }
}
