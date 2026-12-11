//! Contract tests for `atlas_core::codex`.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use atlas_core::codex::parse_codex_root;

#[test]
fn parse_codex_root_empty_dir_returns_empty_vec() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "atlas-codex-contract-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");

    let sessions = parse_codex_root(&dir).expect("empty root must succeed");
    assert!(sessions.is_empty());

    let _ = fs::remove_dir_all(&dir);
}
