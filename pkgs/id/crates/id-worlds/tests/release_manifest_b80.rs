#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::release_manifest::{
    JournalFormatWindow, ReleaseManifest, check_journal_version, current_release_manifest,
};

#[test]
fn current_journal_window_validates_in_range_and_refuses_outside() {
    let window = JournalFormatWindow::current();
    assert!(window.min_read <= window.new_journal_version);
    assert!(window.new_journal_version <= window.max_read);
    assert!(window.max_write <= window.max_read);
    assert!(window.contains(window.new_journal_version));
    assert!(window.check(window.new_journal_version).is_ok());
    assert!(check_journal_version(window.new_journal_version).is_ok());

    let too_high = window.max_read + 1;
    assert!(!window.contains(too_high));
    let err = check_journal_version(too_high).unwrap_err();
    assert_eq!(err.version, too_high);
    assert!(!err.to_string().is_empty());

    let manifest = ReleaseManifest::current();
    assert_eq!(manifest, current_release_manifest());
    let json = manifest.to_json().unwrap();
    assert!(json.contains("journal_format"));
}
