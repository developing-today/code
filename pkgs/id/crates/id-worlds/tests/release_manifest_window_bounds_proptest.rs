//! Property-based tests for `id_worlds::release_manifest` journal-format
//! support window bounds, refusal diagnostics, and JSON serialization.

use id_worlds::release_manifest::{
    JournalFormatWindow, JournalOutsideWindow, ReleaseManifest, check_journal_version,
    current_release_manifest,
};
use id_worlds::world::{JOURNAL_VERSION, MAX_JOURNAL_VERSION};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn window_contains_and_check_agree_across_arbitrary_bounds(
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
            Ok(()) => {
                prop_assert!(expected_in);
            }
            Err(err) => {
                prop_assert!(!expected_in);
                prop_assert_eq!(
                    err,
                    JournalOutsideWindow {
                        version,
                        window,
                    }
                );
                let msg = err.to_string();
                prop_assert!(msg.contains(&version.to_string()));
                prop_assert!(msg.contains(&min_read.to_string()));
                prop_assert!(msg.contains(&max_read.to_string()));
            }
        }
    }

    #[test]
    fn current_window_matches_journal_constants_and_check_journal_version(
        version in prop_oneof![
            Just(0_u32),
            Just(JOURNAL_VERSION),
            Just(MAX_JOURNAL_VERSION),
            Just(MAX_JOURNAL_VERSION.saturating_add(1)),
            Just(u32::MAX),
            any::<u32>(),
        ],
    ) {
        let window = JournalFormatWindow::current();
        prop_assert_eq!(window.min_read, JOURNAL_VERSION);
        prop_assert_eq!(window.max_read, MAX_JOURNAL_VERSION);
        prop_assert_eq!(window.new_journal_version, JOURNAL_VERSION);
        prop_assert_eq!(window.max_write, MAX_JOURNAL_VERSION);
        prop_assert_eq!(current_release_manifest(), ReleaseManifest::current());
        prop_assert_eq!(current_release_manifest().journal_format, window);

        let via_fn = check_journal_version(version);
        let via_method = window.check(version);
        prop_assert_eq!(via_fn, via_method);

        if version >= JOURNAL_VERSION && version <= MAX_JOURNAL_VERSION {
            prop_assert!(via_fn.is_ok());
        } else {
            prop_assert_eq!(
                via_fn,
                Err(JournalOutsideWindow {
                    version,
                    window,
                })
            );
        }
    }

    #[test]
    fn release_manifest_json_serialization_carries_exact_window_fields(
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
        let encoded = manifest.to_json();
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let parsed: Result<serde_json::Value, _> = serde_json::from_str(&json);
            prop_assert!(parsed.is_ok());
            if let Ok(val) = parsed {
                prop_assert_eq!(
                    val["journal_format"]["min_read"].as_u64(),
                    Some(u64::from(min_read))
                );
                prop_assert_eq!(
                    val["journal_format"]["max_read"].as_u64(),
                    Some(u64::from(max_read))
                );
                prop_assert_eq!(
                    val["journal_format"]["new_journal_version"].as_u64(),
                    Some(u64::from(new_journal_version))
                );
                prop_assert_eq!(
                    val["journal_format"]["max_write"].as_u64(),
                    Some(u64::from(max_write))
                );
            }
        }
    }
}
