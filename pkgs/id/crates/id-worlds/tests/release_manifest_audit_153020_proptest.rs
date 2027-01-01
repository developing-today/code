//! Property-based and boundary integration tests for `id_worlds::release_manifest`.
//!
//! Covers `JournalFormatWindow`, `JournalOutsideWindow`, `check_journal_version`,
//! `ReleaseManifest`, and `current_release_manifest` against arbitrary `u32` inputs
//! and `u32` boundary extremes.

use id_worlds::release_manifest::{
    JournalFormatWindow, JournalOutsideWindow, ReleaseManifest, check_journal_version,
    current_release_manifest,
};
use id_worlds::world::{JOURNAL_VERSION, MAX_JOURNAL_VERSION};
use proptest::prelude::*;
use serde_json::Value;

fn assert_is_std_error<E: std::error::Error>(_err: &E) {}

proptest! {
    #[test]
    fn prop_window_contains_and_check_agree_across_arbitrary_windows_and_versions(
        min_read in any::<u32>(),
        max_read in any::<u32>(),
        new_journal_version in any::<u32>(),
        max_write in any::<u32>(),
        alt_new_journal_version in any::<u32>(),
        alt_max_write in any::<u32>(),
        version in any::<u32>(),
    ) {
        let window = JournalFormatWindow {
            min_read,
            max_read,
            new_journal_version,
            max_write,
        };
        let expected_contained = version >= min_read && version <= max_read;

        prop_assert_eq!(window.contains(version), expected_contained);

        if min_read > max_read {
            prop_assert!(!window.contains(version));
        }

        match window.check(version) {
            Ok(()) => {
                prop_assert!(expected_contained);
            }
            Err(err) => {
                prop_assert!(!expected_contained);
                prop_assert_eq!(err.version, version);
                prop_assert_eq!(err.window, window);
                assert_is_std_error(&err);
                let rendered = format!("{err}");
                let expected_version = format!("{version}");
                let expected_range = format!("{min_read}..={max_read}");
                prop_assert!(rendered.contains(&expected_version));
                prop_assert!(rendered.contains(&expected_range));
            }
        }

        let alt_window = JournalFormatWindow {
            min_read,
            max_read,
            new_journal_version: alt_new_journal_version,
            max_write: alt_max_write,
        };
        prop_assert_eq!(alt_window.contains(version), window.contains(version));
        prop_assert_eq!(alt_window.check(version).is_ok(), window.check(version).is_ok());
    }

    #[test]
    fn prop_window_subset_monotonicity_for_valid_ranges(
        a in any::<u32>(),
        b in any::<u32>(),
        c in any::<u32>(),
        d in any::<u32>(),
        version in any::<u32>(),
    ) {
        let mut bounds = [a, b, c, d];
        bounds.sort_unstable();

        let outer = JournalFormatWindow {
            min_read: bounds[0],
            max_read: bounds[3],
            new_journal_version: bounds[0],
            max_write: bounds[3],
        };
        let inner = JournalFormatWindow {
            min_read: bounds[1],
            max_read: bounds[2],
            new_journal_version: bounds[1],
            max_write: bounds[2],
        };

        if inner.contains(version) {
            prop_assert!(outer.contains(version));
            prop_assert!(outer.check(version).is_ok());
        }
        if !outer.contains(version) {
            prop_assert!(!inner.contains(version));
            prop_assert!(inner.check(version).is_err());
        }
    }

    #[test]
    fn prop_check_journal_version_matches_current_window_and_manifest(version in any::<u32>()) {
        let current_window = JournalFormatWindow::current();
        let manifest_window = current_release_manifest().journal_format;

        prop_assert_eq!(current_window, manifest_window);
        prop_assert_eq!(check_journal_version(version), current_window.check(version));
        prop_assert_eq!(
            check_journal_version(version).is_ok(),
            version >= JOURNAL_VERSION && version <= MAX_JOURNAL_VERSION
        );
    }

    #[test]
    fn prop_release_manifest_to_json_preserves_exact_fields_and_determinism(
        min_read in any::<u32>(),
        max_read in any::<u32>(),
        new_journal_version in any::<u32>(),
        max_write in any::<u32>(),
    ) {
        let window = JournalFormatWindow {
            min_read,
            max_read,
            new_journal_version,
            max_write,
        };
        let manifest = ReleaseManifest {
            journal_format: window,
        };

        let Ok(json_first) = manifest.to_json() else {
            return Err(TestCaseError::fail("ReleaseManifest::to_json failed on first call"));
        };
        let Ok(json_second) = manifest.to_json() else {
            return Err(TestCaseError::fail("ReleaseManifest::to_json failed on second call"));
        };
        prop_assert_eq!(&json_first, &json_second);

        let Ok(parsed) = serde_json::from_str::<Value>(&json_first) else {
            return Err(TestCaseError::fail("ReleaseManifest::to_json emitted invalid JSON"));
        };
        let Some(root_obj) = parsed.as_object() else {
            return Err(TestCaseError::fail("ReleaseManifest JSON root must be an object"));
        };
        prop_assert_eq!(root_obj.len(), 1);

        let Some(jf_obj) = root_obj.get("journal_format").and_then(Value::as_object) else {
            return Err(TestCaseError::fail("ReleaseManifest JSON missing journal_format object"));
        };
        prop_assert_eq!(jf_obj.len(), 4);
        prop_assert_eq!(
            jf_obj.get("min_read").and_then(Value::as_u64),
            Some(u64::from(min_read))
        );
        prop_assert_eq!(
            jf_obj.get("max_read").and_then(Value::as_u64),
            Some(u64::from(max_read))
        );
        prop_assert_eq!(
            jf_obj.get("new_journal_version").and_then(Value::as_u64),
            Some(u64::from(new_journal_version))
        );
        prop_assert_eq!(
            jf_obj.get("max_write").and_then(Value::as_u64),
            Some(u64::from(max_write))
        );
    }
}

#[test]
fn current_manifest_and_window_match_world_journal_constants_and_boundaries() -> Result<(), String>
{
    let manifest = current_release_manifest();
    if manifest != ReleaseManifest::current() {
        return Err(String::from(
            "current_release_manifest() must equal ReleaseManifest::current()",
        ));
    }

    let window = manifest.journal_format;
    if window != JournalFormatWindow::current() {
        return Err(String::from(
            "manifest.journal_format must equal JournalFormatWindow::current()",
        ));
    }
    if window.min_read != JOURNAL_VERSION
        || window.max_read != MAX_JOURNAL_VERSION
        || window.new_journal_version != JOURNAL_VERSION
        || window.max_write != MAX_JOURNAL_VERSION
    {
        return Err(String::from(
            "current JournalFormatWindow fields diverged from world constants",
        ));
    }
    if JOURNAL_VERSION == 0 || JOURNAL_VERSION > MAX_JOURNAL_VERSION {
        return Err(String::from(
            "world journal constants violate 1 <= JOURNAL_VERSION <= MAX_JOURNAL_VERSION",
        ));
    }

    if check_journal_version(JOURNAL_VERSION).is_err() {
        return Err(String::from("JOURNAL_VERSION must be accepted"));
    }
    if check_journal_version(MAX_JOURNAL_VERSION).is_err() {
        return Err(String::from("MAX_JOURNAL_VERSION must be accepted"));
    }

    let zero_err = match check_journal_version(0) {
        Ok(()) => return Err(String::from("version 0 must be rejected")),
        Err(err) => err,
    };
    assert_is_std_error(&zero_err);
    if zero_err != (JournalOutsideWindow { version: 0, window }) {
        return Err(String::from("version 0 error payload mismatch"));
    }
    let expected_range = format!("{JOURNAL_VERSION}..={MAX_JOURNAL_VERSION}");
    let zero_display = format!("{zero_err}");
    if !zero_display.contains(&expected_range) {
        return Err(format!(
            "Display output missing range {expected_range}: {zero_display}"
        ));
    }

    if let Some(above_max) = MAX_JOURNAL_VERSION.checked_add(1) {
        match check_journal_version(above_max) {
            Ok(()) => return Err(String::from("MAX_JOURNAL_VERSION + 1 must be rejected")),
            Err(err) => {
                if err.version != above_max || err.window != window {
                    return Err(String::from("above-max error payload mismatch"));
                }
            }
        }
    }

    if MAX_JOURNAL_VERSION < u32::MAX && check_journal_version(u32::MAX).is_ok() {
        return Err(String::from(
            "u32::MAX must be rejected when greater than MAX_JOURNAL_VERSION",
        ));
    }

    let json = manifest
        .to_json()
        .map_err(|err| format!("ReleaseManifest::current().to_json() failed: {err}"))?;
    let parsed: Value = serde_json::from_str(&json)
        .map_err(|err| format!("ReleaseManifest::current() JSON parse failed: {err}"))?;
    let min_val = parsed
        .get("journal_format")
        .and_then(|v| v.get("min_read"))
        .and_then(Value::as_u64);
    let max_val = parsed
        .get("journal_format")
        .and_then(|v| v.get("max_read"))
        .and_then(Value::as_u64);
    if min_val != Some(u64::from(JOURNAL_VERSION))
        || max_val != Some(u64::from(MAX_JOURNAL_VERSION))
    {
        return Err(String::from(
            "current manifest JSON bounds do not match world constants",
        ));
    }

    Ok(())
}

#[test]
fn inverted_singleton_and_full_windows_behave_at_u32_extremes() -> Result<(), String> {
    let zero_singleton = JournalFormatWindow {
        min_read: 0,
        max_read: 0,
        new_journal_version: 0,
        max_write: 0,
    };
    if !zero_singleton.contains(0) || zero_singleton.check(0).is_err() {
        return Err(String::from("0..=0 singleton window must accept 0"));
    }
    if zero_singleton.contains(1) || zero_singleton.check(1).is_ok() {
        return Err(String::from("0..=0 singleton window must reject 1"));
    }

    let max_singleton = JournalFormatWindow {
        min_read: u32::MAX,
        max_read: u32::MAX,
        new_journal_version: u32::MAX,
        max_write: u32::MAX,
    };
    if !max_singleton.contains(u32::MAX) || max_singleton.check(u32::MAX).is_err() {
        return Err(String::from(
            "u32::MAX..=u32::MAX singleton window must accept u32::MAX",
        ));
    }
    if max_singleton.contains(u32::MAX - 1) || max_singleton.check(u32::MAX - 1).is_ok() {
        return Err(String::from(
            "u32::MAX..=u32::MAX singleton window must reject u32::MAX - 1",
        ));
    }

    let inverted = JournalFormatWindow {
        min_read: u32::MAX,
        max_read: 0,
        new_journal_version: JOURNAL_VERSION,
        max_write: MAX_JOURNAL_VERSION,
    };
    for sample in [0, 1, JOURNAL_VERSION, MAX_JOURNAL_VERSION, u32::MAX] {
        if inverted.contains(sample) || inverted.check(sample).is_ok() {
            return Err(format!("inverted window must reject {sample}"));
        }
    }

    let full = JournalFormatWindow {
        min_read: 0,
        max_read: u32::MAX,
        new_journal_version: JOURNAL_VERSION,
        max_write: MAX_JOURNAL_VERSION,
    };
    for sample in [0, 1, JOURNAL_VERSION, MAX_JOURNAL_VERSION, u32::MAX] {
        if !full.contains(sample) || full.check(sample).is_err() {
            return Err(format!("full u32 window must accept {sample}"));
        }
    }

    Ok(())
}
