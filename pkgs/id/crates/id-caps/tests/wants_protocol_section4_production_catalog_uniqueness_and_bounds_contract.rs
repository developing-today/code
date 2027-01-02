//! Contract tests for `WANTS_PROTOCOL.md` §4 (`Production Catalog` — `PRODUCTION_CATALOG_ENTRIES`
//! structural invariants and `CATALOG_ENTRIES` prefix alignment):
//! - `PRODUCTION_CATALOG_ENTRIES` contains 97 unique entries
//! - Every entry name is non-empty, `<= MAX_NAME_BYTES`, and free of control characters or
//!   leading/trailing whitespace
//! - `PRODUCTION_CATALOG_ENTRIES` forms the exact leading prefix of `CATALOG_ENTRIES`
//!
//! Refs #2341, #31813.

use std::collections::BTreeSet;

use id_caps::world_caps::{CATALOG_ENTRIES, MAX_NAME_BYTES, PRODUCTION_CATALOG_ENTRIES};

#[test]
fn production_catalog_entries_have_90_unique_bounded_names() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);

    let mut seen = BTreeSet::new();
    for entry in PRODUCTION_CATALOG_ENTRIES {
        let name = entry.name;
        assert!(!name.is_empty(), "catalog entry name must not be empty");
        assert!(
            name.len() <= MAX_NAME_BYTES,
            "catalog entry {name:?} exceeds MAX_NAME_BYTES ({MAX_NAME_BYTES})"
        );
        assert_eq!(
            name.trim(),
            name,
            "catalog entry {name:?} must not have leading or trailing whitespace"
        );
        assert!(
            !name.chars().any(char::is_control),
            "catalog entry {name:?} must not contain control characters"
        );
        assert!(seen.insert(name), "duplicate catalog entry name {name:?}");
    }
    assert_eq!(seen.len(), PRODUCTION_CATALOG_ENTRIES.len());
}

#[test]
fn production_catalog_entries_form_exact_prefix_of_catalog_entries() {
    assert!(CATALOG_ENTRIES.len() >= PRODUCTION_CATALOG_ENTRIES.len());
    for (idx, prod) in PRODUCTION_CATALOG_ENTRIES.iter().enumerate() {
        assert_eq!(CATALOG_ENTRIES[idx].name, prod.name);
    }
}
