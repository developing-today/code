//! Integration tests for id-worlds release manifest and journal support window (Refs #18850).

use std::error::Error;

use id_worlds::release_manifest::{
    JournalFormatWindow, JournalOutsideWindow, ReleaseManifest, check_journal_version,
    current_release_manifest,
};

#[test]
fn current_release_manifest_matches_journal_format_window_invariants() -> Result<(), Box<dyn Error>>
{
    let manifest = current_release_manifest();
    assert_eq!(manifest, ReleaseManifest::current());

    let window = manifest.journal_format;
    assert_eq!(window, JournalFormatWindow::current());
    assert!(window.min_read >= 1);
    assert!(window.min_read <= window.new_journal_version);
    assert!(window.new_journal_version <= window.max_read);
    assert!(window.new_journal_version <= window.max_write);
    assert!(window.max_write <= window.max_read);

    for version in window.min_read..=window.max_read {
        assert!(window.contains(version));
        window.check(version)?;
        check_journal_version(version)?;
    }

    let json = manifest.to_json()?;
    assert!(json.contains("\"journal_format\""));
    assert!(json.contains("\"min_read\""));
    assert!(json.contains("\"max_read\""));
    assert!(json.contains("\"new_journal_version\""));
    assert!(json.contains("\"max_write\""));
    Ok(())
}

#[test]
fn out_of_window_journal_versions_refuse_loudly_with_context() -> Result<(), Box<dyn Error>> {
    let window = JournalFormatWindow::current();

    let below = window.min_read - 1;
    assert!(!window.contains(below));
    let below_err = match check_journal_version(below) {
        Ok(()) => return Err("expected below-window version to fail".into()),
        Err(err) => err,
    };
    assert_eq!(
        below_err,
        JournalOutsideWindow {
            version: below,
            window,
        }
    );
    assert!(below_err.to_string().contains(&below.to_string()));

    let above = window.max_read + 1;
    assert!(!window.contains(above));
    let above_err = match check_journal_version(above) {
        Ok(()) => return Err("expected above-window version to fail".into()),
        Err(err) => err,
    };
    assert_eq!(
        above_err,
        JournalOutsideWindow {
            version: above,
            window,
        }
    );
    let msg = above_err.to_string();
    assert!(msg.contains(&above.to_string()));
    assert!(msg.contains("outside this release's support window"));
    Ok(())
}
