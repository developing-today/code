#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_kv::launch::{LaunchError, database_path, load, record_path};
use std::path::Path;

#[test]
fn launch_paths_and_missing_session_error() {
    let base = Path::new("/tmp/fleet-kv-state");
    let rec = record_path(base, "sess-1");
    let db = database_path(base);
    assert!(rec.starts_with(base));
    assert!(db.starts_with(base));

    let err = load(base, None).unwrap_err();
    assert!(matches!(err, LaunchError::NoSession));
    assert!(!err.code().is_empty());
    assert!(!err.to_string().is_empty());
}
