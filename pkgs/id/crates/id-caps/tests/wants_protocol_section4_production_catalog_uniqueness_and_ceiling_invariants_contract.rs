//! Contract tests for `WANTS_PROTOCOL.md` §4 (`Production Catalog` — `PRODUCTION_CATALOG_ENTRIES`
//! count, uniqueness, name-length hygiene, `is_known` parity, and `default_ceiling_names`
//! subset invariant):
//! - `PRODUCTION_CATALOG_ENTRIES.len() == 97` and `CATALOG.len() == 97`
//! - Every entry name is unique, non-empty, and `<= MAX_NAME_BYTES`
//! - `is_known(name)` is true for every `CATALOG` entry and false for `UNKNOWN_CAP_USAGE_KEY`
//! - `default_ceiling_names()` is a strict subset of `catalog_names()` and contains only
//!   `DefaultCeiling::Included` providers
//!
//! Refs #2341, #31813.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CATALOG, DefaultCeiling, MAX_NAME_BYTES, PRODUCTION_CATALOG_ENTRIES, UNKNOWN_CAP_USAGE_KEY,
    catalog_names, default_ceiling_names, is_known,
};

#[test]
fn production_catalog_count_uniqueness_and_is_known_invariants() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);
    assert_eq!(CATALOG.len(), 110);

    let mut seen = BTreeSet::new();
    for (entry, &name) in PRODUCTION_CATALOG_ENTRIES.iter().zip(CATALOG.iter()) {
        assert_eq!(entry.name, name);
        assert!(!name.is_empty());
        assert!(name.len() <= MAX_NAME_BYTES);
        assert!(seen.insert(name), "duplicate catalog entry {name}");
        assert!(is_known(name), "catalog entry {name} must be known");
    }

    assert!(!is_known(UNKNOWN_CAP_USAGE_KEY));
    assert!(!is_known("definitely.not.in.catalog"));
}

#[test]
fn default_ceiling_names_is_strict_subset_of_catalog_names() {
    let all = catalog_names();
    let defaults = default_ceiling_names();

    assert!(defaults.is_subset(&all));
    assert!(defaults.len() < all.len());

    for entry in PRODUCTION_CATALOG_ENTRIES {
        match entry.default_ceiling {
            DefaultCeiling::Included => assert!(defaults.contains(entry.name)),
            DefaultCeiling::Excluded => assert!(!defaults.contains(entry.name)),
        }
    }
}
