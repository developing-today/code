//! Contract tests for `atlas_core::opencode_sweep`.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use atlas_core::opencode_sweep::{load_cursor, save_cursor, CURSOR_FILE, SOURCE_REF_PREFIX};

#[test]
fn opencode_sweep_constants_and_cursor_roundtrip() {
    assert_eq!(CURSOR_FILE, "opencode-cursor.json");
    assert_eq!(SOURCE_REF_PREFIX, "opencode-session:");

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "atlas-opencode-sweep-contract-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");

    let initial = load_cursor(&dir).expect("missing cursor returns default");
    save_cursor(&dir, &initial).expect("save cursor");
    let reloaded = load_cursor(&dir).expect("reload cursor");
    assert_eq!(initial, reloaded);

    let _ = fs::remove_dir_all(&dir);
}
