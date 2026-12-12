#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_kv::catalog::{
    Class, DOOR_GROUP_GRANT, DOOR_NAMESPACE_PLACEMENT, DOOR_NAMESPACE_SCOPE, document_text,
    entries, find, is_known,
};

#[test]
fn catalog_entries_lookup_and_door_queries() {
    assert_eq!(Class::Read.as_str(), "read");
    assert_eq!(Class::Write.as_str(), "write");
    assert_eq!(Class::Admin.as_str(), "admin");

    assert!(DOOR_NAMESPACE_SCOPE.contains("kv_namespaces"));
    assert!(DOOR_NAMESPACE_PLACEMENT.contains("kv_namespace_placement"));
    assert!(DOOR_GROUP_GRANT.contains("kv_grants"));

    let list = entries();
    assert!(!list.is_empty());
    let first = &list[0];
    assert!(is_known(first.sql));
    assert_eq!(find(first.sql).unwrap().name, first.name);
    assert!(!is_known("SELECT 1 FROM nonexistent_table_xyz"));
    assert!(!document_text().is_empty());
}
