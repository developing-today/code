//! Property-based invariants for `id_worlds::release_manifest`.
//!
//! Additive integration suite covering `JournalFormatWindow`,
//! `JournalOutsideWindow`, `check_journal_version`, and `ReleaseManifest`
//! JSON structure without modifying production code.
//!
//! Refs #20785

use id_worlds::release_manifest::{
    JournalFormatWindow, JournalOutsideWindow, ReleaseManifest, check_journal_version,
    current_release_manifest,
};
use id_worlds::world::{JOURNAL_VERSION, MAX_JOURNAL_VERSION};
use proptest::prelude::*;
use serde_json::Value;

proptest! {
    #[test]
    fn window_contains_iff_check_ok_and_error_carries_context(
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
        let expected_in = version >= min_read && version <= max_read;
        prop_assert_eq!(window.contains(version), expected_in);
        match window.check(version) {
            Ok(()) => prop_assert!(expected_in),
            Err(err) => {
                prop_assert!(!expected_in);
                let expected = JournalOutsideWindow { version, window };
                prop_assert_eq!(err, expected);
                let rendered = err.to_string();
                prop_assert!(rendered.contains(&version.to_string()));
                prop_assert!(rendered.contains(&min_read.to_string()));
                prop_assert!(rendered.contains(&max_read.to_string()));
            }
        }
    }

    #[test]
    fn current_manifest_and_check_match_journal_constants(offset in 1_u32..500) {
        let manifest = current_release_manifest();
        prop_assert_eq!(manifest, ReleaseManifest::current());
        let w = manifest.journal_format;
        prop_assert_eq!(w.min_read, JOURNAL_VERSION);
        prop_assert_eq!(w.new_journal_version, JOURNAL_VERSION);
        prop_assert_eq!(w.max_read, MAX_JOURNAL_VERSION);
        prop_assert_eq!(w.max_write, MAX_JOURNAL_VERSION);

        for v in JOURNAL_VERSION..=MAX_JOURNAL_VERSION {
            prop_assert!(check_journal_version(v).is_ok());
        }
        let too_high = MAX_JOURNAL_VERSION.saturating_add(offset);
        if too_high > MAX_JOURNAL_VERSION {
            prop_assert!(check_journal_version(too_high).is_err());
        }
        if JOURNAL_VERSION > 0 {
            prop_assert!(check_journal_version(0).is_err());
        }

        let json_str = match manifest.to_json() {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "to_json failed: {err}");
                return Ok(());
            }
        };
        let parsed: Value = match serde_json::from_str(&json_str) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "JSON parse failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(parsed["journal_format"]["min_read"].as_u64(), Some(u64::from(JOURNAL_VERSION)));
        prop_assert_eq!(parsed["journal_format"]["max_read"].as_u64(), Some(u64::from(MAX_JOURNAL_VERSION)));
    }
}
