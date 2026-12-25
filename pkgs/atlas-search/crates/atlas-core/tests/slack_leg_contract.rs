//! Contract tests for `atlas_core::slack_leg`.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use atlas_core::slack_leg::{empty_allowlist, load_cursors};

#[test]
fn empty_allowlist_and_default_cursors() {
    assert!(empty_allowlist().is_empty());

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "atlas-slack-leg-contract-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");

    assert!(load_cursors(&dir).is_ok());

    let _ = fs::remove_dir_all(&dir);
}
