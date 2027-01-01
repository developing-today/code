//! Edge-case property-based tests for `id_worlds::release_manifest` (Refs #20785).

use std::collections::BTreeSet;

use id_worlds::release_manifest::{
    JournalFormatWindow, JournalOutsideWindow, ReleaseManifest, check_journal_version,
    current_release_manifest,
};
use id_worlds::world::{JOURNAL_VERSION, MAX_JOURNAL_VERSION};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// An inverted window (`min_read > max_read`) contains no `u32` version at all
    /// and refuses every probe with `JournalOutsideWindow` carrying the exact window.
    #[test]
    fn prop_inverted_window_refuses_all_versions_including_bounds(
        a in any::<u32>(),
        b in any::<u32>(),
        probe in any::<u32>(),
    ) {
        prop_assume!(a != b);
        let (max_read, min_read) = if a < b { (a, b) } else { (b, a) };
        let window = JournalFormatWindow {
            min_read,
            max_read,
            new_journal_version: min_read,
            max_write: max_read,
        };

        for version in [0_u32, min_read, max_read, probe, u32::MAX] {
            prop_assert!(!window.contains(version));
            prop_assert_eq!(
                window.check(version),
                Err(JournalOutsideWindow { version, window })
            );
        }
    }

    /// A singleton window (`min_read == max_read`) accepts strictly that single
    /// version and refuses both immediate neighbors (when distinct).
    #[test]
    fn prop_singleton_window_accepts_only_exact_version(
        target in any::<u32>(),
        other in any::<u32>(),
    ) {
        let window = JournalFormatWindow {
            min_read: target,
            max_read: target,
            new_journal_version: target,
            max_write: target,
        };
        prop_assert!(window.contains(target));
        prop_assert_eq!(window.check(target), Ok(()));

        if let Some(below) = target.checked_sub(1) {
            prop_assert!(!window.contains(below));
            prop_assert_eq!(
                window.check(below),
                Err(JournalOutsideWindow {
                    version: below,
                    window,
                })
            );
        }
        if let Some(above) = target.checked_add(1) {
            prop_assert!(!window.contains(above));
            prop_assert_eq!(
                window.check(above),
                Err(JournalOutsideWindow {
                    version: above,
                    window,
                })
            );
        }
        if other != target {
            prop_assert!(!window.contains(other));
            prop_assert!(window.check(other).is_err());
        }
    }

    /// `contains` and `check` depend solely on `min_read..=max_read`, independent
    /// of `new_journal_version` and `max_write`, and `ReleaseManifest::to_json`
    /// emits the exact canonical schema keys.
    #[test]
    fn prop_write_fields_do_not_affect_read_window_and_json_keys_are_exact(
        min_read in any::<u32>(),
        max_read in any::<u32>(),
        new_a in any::<u32>(),
        new_b in any::<u32>(),
        write_a in any::<u32>(),
        write_b in any::<u32>(),
        version in any::<u32>(),
    ) {
        let win_a = JournalFormatWindow {
            min_read,
            max_read,
            new_journal_version: new_a,
            max_write: write_a,
        };
        let win_b = JournalFormatWindow {
            min_read,
            max_read,
            new_journal_version: new_b,
            max_write: write_b,
        };
        prop_assert_eq!(win_a.contains(version), win_b.contains(version));
        prop_assert_eq!(win_a.check(version).is_ok(), win_b.check(version).is_ok());

        let manifest = ReleaseManifest {
            journal_format: win_a,
        };
        let json = manifest
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let parsed: serde_json::Value =
            serde_json::from_str(&json).map_err(|err| TestCaseError::fail(format!("{err}")))?;

        let root_obj = parsed
            .as_object()
            .ok_or_else(|| TestCaseError::fail("manifest JSON root must be an object"))?;
        let root_keys: BTreeSet<&str> = root_obj.keys().map(String::as_str).collect();
        prop_assert_eq!(root_keys, BTreeSet::from(["journal_format"]));

        let jf_obj = root_obj
            .get("journal_format")
            .and_then(serde_json::Value::as_object)
            .ok_or_else(|| TestCaseError::fail("journal_format must be an object"))?;
        let jf_keys: BTreeSet<&str> = jf_obj.keys().map(String::as_str).collect();
        prop_assert_eq!(
            jf_keys,
            BTreeSet::from(["min_read", "max_read", "new_journal_version", "max_write"])
        );
    }

    /// `current_release_manifest()` matches `ReleaseManifest::current()`, derives
    /// directly from `JOURNAL_VERSION` / `MAX_JOURNAL_VERSION`, and agrees with
    /// `check_journal_version` at the boundary values.
    #[test]
    fn prop_current_manifest_and_check_journal_version_boundaries(
        extra in 1_u32..1000,
    ) {
        let current = current_release_manifest();
        prop_assert_eq!(current, ReleaseManifest::current());
        prop_assert_eq!(current.journal_format.min_read, JOURNAL_VERSION);
        prop_assert_eq!(current.journal_format.max_read, MAX_JOURNAL_VERSION);
        prop_assert_eq!(current.journal_format.new_journal_version, JOURNAL_VERSION);
        prop_assert_eq!(current.journal_format.max_write, MAX_JOURNAL_VERSION);

        prop_assert_eq!(check_journal_version(JOURNAL_VERSION), Ok(()));
        prop_assert_eq!(check_journal_version(MAX_JOURNAL_VERSION), Ok(()));
        if let Some(below) = JOURNAL_VERSION.checked_sub(1) {
            prop_assert!(check_journal_version(below).is_err());
        }
        if let Some(above) = MAX_JOURNAL_VERSION.checked_add(extra) {
            let err = check_journal_version(above);
            prop_assert_eq!(
                err,
                Err(JournalOutsideWindow {
                    version: above,
                    window: current.journal_format,
                })
            );
        }
    }
}
