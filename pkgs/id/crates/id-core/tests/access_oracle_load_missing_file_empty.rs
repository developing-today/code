//! AccessPolicy oracle: load_allowed_nodes handles missing file.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use id_core::access::load_allowed_nodes;

#[test]
fn load_allowed_nodes_returns_empty_for_missing_file() {
    let dir = std::env::temp_dir().join(format!("access-oracle-missing-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");

    assert!(load_allowed_nodes(&dir).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
