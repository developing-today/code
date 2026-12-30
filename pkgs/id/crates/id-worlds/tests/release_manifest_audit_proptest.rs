//! Property-based audit tests for `id_worlds::release_manifest`
//! (`pkgs/id/crates/id-worlds/src/release_manifest.rs`, Refs #20785).
//!
//! Exercises `JournalFormatWindow` boundary partitioning, `JournalOutsideWindow`
//! diagnostic formatting, `check_journal_version` parity with the current build's
//! journal constants, and `ReleaseManifest::to_json` serialization fidelity.

#![allow(missing_docs)]

use id_worlds::release_manifest::{
    JournalFormatWindow, JournalOutsideWindow, ReleaseManifest, check_journal_version,
    current_release_manifest,
};
use id_worlds::world::{JOURNAL_VERSION, MAX_JOURNAL_VERSION};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `current_release_manifest()` matches `ReleaseManifest::current()`, aligns
    /// with `JOURNAL_VERSION` / `MAX_JOURNAL_VERSION`, and serializes cleanly to
    /// JSON with exact integer fields.
    #[test]
    fn current_manifest_matches_journal_constants_and_json_schema(
        _dummy in 0_u8..1_u8,
    ) {
        let manifest = current_release_manifest();
        prop_assert_eq!(manifest, ReleaseManifest::current());

        let win = manifest.journal_format;
        prop_assert_eq!(win, JournalFormatWindow::current());
        prop_assert_eq!(win.min_read, JOURNAL_VERSION);
        prop_assert_eq!(win.max_read, MAX_JOURNAL_VERSION);
        prop_assert_eq!(win.new_journal_version, JOURNAL_VERSION);
        prop_assert_eq!(win.max_write, MAX_JOURNAL_VERSION);
        prop_assert!(win.min_read <= win.max_read);
        prop_assert!(win.contains(win.new_journal_version));
        prop_assert!(win.contains(win.max_write));

        let json_str = manifest
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("to_json: {err}")))?;
        let val: serde_json::Value = serde_json::from_str(&json_str)
            .map_err(|err| TestCaseError::fail(format!("parse json: {err}")))?;
        let jf = val
            .get("journal_format")
            .ok_or_else(|| TestCaseError::fail("missing journal_format key"))?;
        prop_assert_eq!(
            jf.get("min_read").and_then(serde_json::Value::as_u64),
            Some(u64::from(JOURNAL_VERSION))
        );
        prop_assert_eq!(
            jf.get("max_read").and_then(serde_json::Value::as_u64),
            Some(u64::from(MAX_JOURNAL_VERSION))
        );
        prop_assert_eq!(
            jf.get("new_journal_version").and_then(serde_json::Value::as_u64),
            Some(u64::from(JOURNAL_VERSION))
        );
        prop_assert_eq!(
            jf.get("max_write").and_then(serde_json::Value::as_u64),
            Some(u64::from(MAX_JOURNAL_VERSION))
        );
    }

    /// For any valid `JournalFormatWindow`, `contains(v)` and `check(v)` agree
    /// across the entire `u32` domain, and refused versions produce a diagnostic
    /// `JournalOutsideWindow` naming the version and window bounds.
    #[test]
    fn custom_window_contains_and_check_partition_all_u32(
        a in any::<u32>(),
        b in any::<u32>(),
        version in any::<u32>(),
    ) {
        let min_read = a.min(b);
        let max_read = a.max(b);
        let window = JournalFormatWindow {
            min_read,
            max_read,
            new_journal_version: min_read,
            max_write: max_read,
        };
        let inside = version >= min_read && version <= max_read;
        prop_assert_eq!(window.contains(version), inside);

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

    /// `check_journal_version` agrees identically with `JournalFormatWindow::current().check`
    /// and always refuses version `0` and versions above `MAX_JOURNAL_VERSION`.
    #[test]
    fn check_journal_version_matches_current_window(
        version in any::<u32>(),
        future_delta in 1_u32..=1_000_u32,
    ) {
        prop_assert_eq!(
            check_journal_version(version),
            JournalFormatWindow::current().check(version)
        );
        if JOURNAL_VERSION > 0 {
            prop_assert!(check_journal_version(0).is_err());
        }
        let future = MAX_JOURNAL_VERSION.saturating_add(future_delta);
        if future > MAX_JOURNAL_VERSION {
            prop_assert!(check_journal_version(future).is_err());
        }
    }
}
