//! Property-based tests for [`id_worlds::release_manifest`] journal-format
//! support windows, version checks, error formatting, and JSON serialization.
//!
//! Refs #20785.

use id_worlds::release_manifest::{
    JournalFormatWindow, JournalOutsideWindow, ReleaseManifest, check_journal_version,
    current_release_manifest,
};
use id_worlds::world::{JOURNAL_VERSION, MAX_JOURNAL_VERSION};
use proptest::prelude::*;

proptest! {
    #[test]
    fn current_window_matches_journal_constants_and_free_function(version in any::<u32>()) {
        let current = JournalFormatWindow::current();
        prop_assert_eq!(current.min_read, JOURNAL_VERSION);
        prop_assert_eq!(current.max_read, MAX_JOURNAL_VERSION);
        prop_assert_eq!(current.new_journal_version, JOURNAL_VERSION);
        prop_assert_eq!(current.max_write, MAX_JOURNAL_VERSION);
        prop_assert!(current.min_read <= current.max_read);
        prop_assert!(current.new_journal_version <= current.max_write);

        prop_assert_eq!(current_release_manifest(), ReleaseManifest::current());
        prop_assert_eq!(ReleaseManifest::current().journal_format, current);
        prop_assert_eq!(check_journal_version(version), current.check(version));
    }

    #[test]
    fn arbitrary_window_contains_check_and_display_are_consistent(
        min_read in any::<u32>(),
        max_read in any::<u32>(),
        new_journal_version in any::<u32>(),
        max_write in any::<u32>(),
        version in any::<u32>(),
    ) {
        let window = JournalFormatWindow {
            min_read,
            max_read,
            new_journal_version,
            max_write,
        };
        let inside = version >= min_read && version <= max_read;
        prop_assert_eq!(window.contains(version), inside);

        if min_read > max_read {
            prop_assert!(!window.contains(version));
        }

        match window.check(version) {
            Ok(()) => prop_assert!(inside),
            Err(err) => {
                prop_assert!(!inside);
                prop_assert_eq!(err, JournalOutsideWindow { version, window });
                let rendered = err.to_string();
                prop_assert!(rendered.contains(&version.to_string()));
                prop_assert!(rendered.contains(&min_read.to_string()));
                prop_assert!(rendered.contains(&max_read.to_string()));
            }
        }
    }

    #[test]
    fn release_manifest_to_json_preserves_all_window_fields(
        min_read in any::<u32>(),
        max_read in any::<u32>(),
        new_journal_version in any::<u32>(),
        max_write in any::<u32>(),
    ) {
        let manifest = ReleaseManifest {
            journal_format: JournalFormatWindow {
                min_read,
                max_read,
                new_journal_version,
                max_write,
            },
        };
        let json = match manifest.to_json() {
            Ok(serialized) => serialized,
            Err(err) => {
                prop_assert!(false, "ReleaseManifest::to_json failed: {err}");
                return Ok(());
            }
        };
        let parsed: serde_json::Value = match serde_json::from_str(&json) {
            Ok(value) => value,
            Err(err) => {
                prop_assert!(false, "serialized manifest was not valid JSON: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(
            parsed["journal_format"]["min_read"].as_u64(),
            Some(u64::from(min_read))
        );
        prop_assert_eq!(
            parsed["journal_format"]["max_read"].as_u64(),
            Some(u64::from(max_read))
        );
        prop_assert_eq!(
            parsed["journal_format"]["new_journal_version"].as_u64(),
            Some(u64::from(new_journal_version))
        );
        prop_assert_eq!(
            parsed["journal_format"]["max_write"].as_u64(),
            Some(u64::from(max_write))
        );
    }
}
