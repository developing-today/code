#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_cli::app_manifest::{Accessibility, Platforms, discover_apps};

#[test]
fn discover_apps_handles_empty_and_missing_directories() {
    let dir = tempfile::tempdir().unwrap();
    let empty = discover_apps(dir.path());
    assert!(empty.apps.is_empty());
    assert!(empty.errors.is_empty());

    let missing = discover_apps(dir.path().join("does-not-exist"));
    assert!(missing.apps.is_empty());
    assert!(!missing.errors.is_empty());
}

#[test]
fn accessibility_and_platforms_defaults_are_empty() {
    let acc = Accessibility::default();
    assert!(acc.input_modalities.is_empty());
    assert!(acc.timing_pressure.is_none());

    let plat = Platforms::default();
    assert!(plat.supported.is_empty());
    assert!(!plat.line_mode);
    assert!(plat.permissions.is_empty());
}
