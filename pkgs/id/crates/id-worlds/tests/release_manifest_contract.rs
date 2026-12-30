#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_worlds::release_manifest::{
    JournalFormatWindow, ReleaseManifest, check_journal_version, current_release_manifest,
};

#[test]
fn journal_format_window_accepts_bounds_and_rejects_out_of_range() {
    let window = JournalFormatWindow::current();
    assert!(window.min_read <= window.new_journal_version);
    assert!(window.new_journal_version <= window.max_read);
    assert!(window.contains(window.min_read));
    assert!(window.contains(window.max_read));
    assert!(!window.contains(window.max_read + 1));

    assert!(check_journal_version(window.new_journal_version).is_ok());
    let err = window.check(window.max_read + 1).unwrap_err();
    assert_eq!(err.version, window.max_read + 1);
    assert!(err.to_string().contains(&(window.max_read + 1).to_string()));

    let manifest = current_release_manifest();
    assert_eq!(manifest, ReleaseManifest::current());
    let json = manifest.to_json().unwrap();
    assert!(json.contains("journal_format"));
}
