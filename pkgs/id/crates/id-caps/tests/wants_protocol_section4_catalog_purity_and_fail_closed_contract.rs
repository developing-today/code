//! Contract tests for `WANTS_PROTOCOL.md` §4 (`Production Catalog` — `PROVIDER_REGISTRY`
//! purity classification parity and fail-closed defaults for unregistered names):
//! - For every entry in `PRODUCTION_CATALOG_ENTRIES`:
//!   - `PROVIDER_REGISTRY.purity_for_name(entry.name) == entry.purity()`
//!   - `PROVIDER_REGISTRY.min_purity_level_for_name(entry.name) == entry.min_purity_level()`
//!   - `entry.min_purity_level() == min_purity_level_for_known_provider(entry.name)`
//! - For unregistered names (`UNKNOWN_CAP_USAGE_KEY`, `"*"`, `"definitely.unregistered"`):
//!   - `purity_for_name` fails closed to `PurityClass::Impure(ImpurityKind::Unknown)`
//!   - `min_purity_level_for_name` fails closed to `PurityLevel::UnscopedImpure`
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{
    ImpurityKind, PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, PurityClass, PurityLevel,
    UNKNOWN_CAP_USAGE_KEY, min_purity_level_for_known_provider,
};

#[test]
fn production_catalog_purity_and_min_level_match_registry_lookup() {
    for entry in PRODUCTION_CATALOG_ENTRIES {
        assert_eq!(
            PROVIDER_REGISTRY.purity_for_name(entry.name),
            entry.purity(),
            "purity mismatch for {}",
            entry.name
        );
        assert_eq!(
            PROVIDER_REGISTRY.min_purity_level_for_name(entry.name),
            entry.min_purity_level(),
            "min purity level mismatch for {}",
            entry.name
        );
        assert_eq!(
            entry.min_purity_level(),
            min_purity_level_for_known_provider(entry.name),
            "known provider level helper mismatch for {}",
            entry.name
        );
    }
}

#[test]
fn unregistered_and_wildcard_names_fail_closed_in_registry_purity_lookup() {
    for name in [UNKNOWN_CAP_USAGE_KEY, "*", "definitely.unregistered"] {
        assert_eq!(
            PROVIDER_REGISTRY.purity_for_name(name),
            PurityClass::Impure(ImpurityKind::Unknown)
        );
        assert_eq!(
            PROVIDER_REGISTRY.min_purity_level_for_name(name),
            PurityLevel::UnscopedImpure
        );
    }
}
