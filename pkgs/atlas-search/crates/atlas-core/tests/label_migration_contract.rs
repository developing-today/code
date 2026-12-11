//! Contract tests for `atlas_core::label_migration`.

use atlas_core::label_migration::{MigrationDirection, PUBLISHED_LABEL_TABLES};

#[test]
fn label_migration_tables_and_direction_serialization() {
    assert_eq!(PUBLISHED_LABEL_TABLES, ["chunks", "session_labels"]);
    assert_eq!(
        serde_json::to_string(&MigrationDirection::Forward).unwrap(),
        "\"forward\""
    );
    assert_eq!(
        serde_json::to_string(&MigrationDirection::Rollback).unwrap(),
        "\"rollback\""
    );
}
