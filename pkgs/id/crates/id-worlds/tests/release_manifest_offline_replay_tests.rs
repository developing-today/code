//! Defensive offline-replay verification tests for `id_worlds::release_manifest`.
//!
//! Covers `JournalFormatWindow`, `JournalOutsideWindow`, `check_journal_version`,
//! and `ReleaseManifest` invariants:
//! - derivation of the current window from `JOURNAL_VERSION` / `MAX_JOURNAL_VERSION`,
//! - loud refusal of version 0, `MAX_JOURNAL_VERSION + 1`, and `u32::MAX`,
//! - Track I §7 raised-floor deprecation window boundary enforcement,
//! - fail-closed refusal on a degenerate inverted window (`min_read > max_read`),
//! - `Display` formatting and `std::error::Error` conformance,
//! - machine-readable `ReleaseManifest::to_json` round-trip fidelity.

use id_worlds::release_manifest::{
    JournalFormatWindow, JournalOutsideWindow, ReleaseManifest, check_journal_version,
    current_release_manifest,
};
use id_worlds::world::{JOURNAL_VERSION, MAX_JOURNAL_VERSION};

#[test]
fn current_window_invariants_and_inclusive_bounds() {
    let window = JournalFormatWindow::current();
    assert_eq!(window.min_read, JOURNAL_VERSION);
    assert_eq!(window.new_journal_version, JOURNAL_VERSION);
    assert_eq!(window.max_read, MAX_JOURNAL_VERSION);
    assert_eq!(window.max_write, MAX_JOURNAL_VERSION);
    assert!(window.min_read <= window.new_journal_version);
    assert!(window.new_journal_version <= window.max_write);
    assert!(window.max_write <= window.max_read);

    for version in window.min_read..=window.max_read {
        assert!(window.contains(version));
        assert!(check_journal_version(version).is_ok());
    }
}

#[test]
fn check_journal_version_rejects_zero_above_max_and_u32_max() {
    let window = JournalFormatWindow::current();
    let too_new = MAX_JOURNAL_VERSION.saturating_add(1);

    for bad_version in [0u32, too_new, u32::MAX] {
        assert!(!window.contains(bad_version));
        let result = check_journal_version(bad_version);
        assert_eq!(
            result,
            Err(JournalOutsideWindow {
                version: bad_version,
                window,
            })
        );
    }
}

#[test]
fn custom_deprecated_floor_window_refuses_below_floor_and_above_ceiling() {
    let window = JournalFormatWindow {
        min_read: 3,
        max_read: 5,
        new_journal_version: 4,
        max_write: 5,
    };

    for refused in [0u32, 1, 2, 6, u32::MAX] {
        assert!(!window.contains(refused));
        assert_eq!(
            window.check(refused),
            Err(JournalOutsideWindow {
                version: refused,
                window,
            })
        );
    }

    for accepted in 3u32..=5 {
        assert!(window.contains(accepted));
        assert!(window.check(accepted).is_ok());
    }
}

#[test]
fn inverted_window_refuses_all_versions_defensively() {
    let inverted = JournalFormatWindow {
        min_read: 5,
        max_read: 2,
        new_journal_version: 5,
        max_write: 2,
    };

    for version in [0u32, 1, 2, 3, 4, 5, 6, u32::MAX] {
        assert!(!inverted.contains(version));
        assert!(inverted.check(version).is_err());
    }
}

#[test]
fn journal_outside_window_display_names_version_and_bounds() {
    let window = JournalFormatWindow {
        min_read: 2,
        max_read: 4,
        new_journal_version: 2,
        max_write: 4,
    };
    let err = JournalOutsideWindow { version: 7, window };
    let msg = err.to_string();
    assert!(msg.contains("version 7"));
    assert!(msg.contains("2..=4"));
    assert!(msg.contains("outside this release's support window"));

    let as_error: &dyn std::error::Error = &err;
    assert_eq!(as_error.to_string(), msg);
}

#[test]
fn release_manifest_to_json_emits_exact_window_fields() -> Result<(), Box<dyn std::error::Error>> {
    let manifest = current_release_manifest();
    assert_eq!(manifest, ReleaseManifest::current());

    let rendered = manifest.to_json()?;
    let parsed: serde_json::Value = serde_json::from_str(&rendered)?;
    let jf = &parsed["journal_format"];
    assert_eq!(jf["min_read"], u64::from(manifest.journal_format.min_read));
    assert_eq!(jf["max_read"], u64::from(manifest.journal_format.max_read));
    assert_eq!(
        jf["new_journal_version"],
        u64::from(manifest.journal_format.new_journal_version)
    );
    assert_eq!(
        jf["max_write"],
        u64::from(manifest.journal_format.max_write)
    );
    Ok(())
}
