//! Contract tests for `atlas_core::source_registry`.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use atlas_core::source_registry::{
    SOURCE_REGISTRY_DDL, open_source_registry, resolve_source, source_root,
};

#[test]
fn open_source_registry_initializes_empty_tables() {
    assert!(SOURCE_REGISTRY_DDL.contains("source_roots"));

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "atlas-source-registry-contract-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    let db_path = dir.join("registry.sqlite");

    let conn = open_source_registry(&db_path).expect("open registry");
    assert!(source_root(&conn, "missing-root").unwrap().is_none());
    assert!(resolve_source(&conn, "repo@abc:file").unwrap().is_none());

    drop(conn);
    let _ = fs::remove_dir_all(&dir);
}
