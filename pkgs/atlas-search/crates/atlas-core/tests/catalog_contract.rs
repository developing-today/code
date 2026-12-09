//! Contract tests for `atlas_core::catalog`.

use atlas_core::catalog::{ColdCatalog, ColdLookup, VersionKey};

#[test]
fn version_key_ordering_is_lexicographic() {
    let a1 = VersionKey {
        file_id: "a".to_string(),
        version_seq: 1,
    };
    let a2 = VersionKey {
        file_id: "a".to_string(),
        version_seq: 2,
    };
    let b1 = VersionKey {
        file_id: "b".to_string(),
        version_seq: 1,
    };
    assert!(a1 < a2);
    assert!(a2 < b1);
}

#[test]
fn empty_cold_catalog_defaults_and_lookups() {
    let catalog = ColdCatalog::new();
    assert!(catalog.is_empty());
    assert_eq!(catalog.len(), 0);
    assert!(catalog.shard_ids().is_empty());
    assert!(catalog.resolve("file-1", 1).is_none());
    assert!(!catalog.is_cold("file-1", 1));
    assert_eq!(catalog.lookup("file-1", 1), ColdLookup::Unknown);
}
