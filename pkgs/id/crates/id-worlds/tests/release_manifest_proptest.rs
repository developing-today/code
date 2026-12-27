//! Property-based integration tests for `id_worlds::release_manifest`.
//!
//! Covers `JournalFormatWindow::current()` structural laws against
//! `JOURNAL_VERSION` / `MAX_JOURNAL_VERSION`, interval convexity and exact
//! boundary refusal on valid windows, empty-acceptance behavior on inverted
//! windows (`min_read > max_read`), `JournalOutsideWindow` `Error`/`Display`
//! fidelity, and `ReleaseManifest::to_json()` determinism and exact key schema.

use std::error::Error;

use id_worlds::release_manifest::{
    JournalFormatWindow, JournalOutsideWindow, ReleaseManifest, check_journal_version,
    current_release_manifest,
};
use id_worlds::world::{JOURNAL_VERSION, MAX_JOURNAL_VERSION};
use proptest::prelude::*;

proptest! {
    /// For any valid window (`min_read <= max_read`), membership is convex
    /// (`a <= b <= c` and `a, c` in window implies `b` in window) and exact
    /// exterior neighbors (`min_read - 1`, `max_read + 1`) are always refused.
    #[test]
    fn valid_window_interval_convexity_and_exact_boundaries(
        bound_a in any::<u32>(),
        bound_b in any::<u32>(),
        v1 in any::<u32>(),
        v2 in any::<u32>(),
        v3 in any::<u32>(),
    ) {
        let min_read = bound_a.min(bound_b);
        let max_read = bound_a.max(bound_b);
        let window = JournalFormatWindow {
            min_read,
            max_read,
            new_journal_version: min_read,
            max_write: max_read,
        };

        prop_assert!(window.contains(min_read));
        prop_assert!(window.contains(max_read));
        prop_assert_eq!(window.check(min_read), Ok(()));
        prop_assert_eq!(window.check(max_read), Ok(()));

        if let Some(below) = min_read.checked_sub(1) {
            prop_assert!(!window.contains(below));
            prop_assert_eq!(
                window.check(below),
                Err(JournalOutsideWindow {
                    version: below,
                    window,
                })
            );
        }
        if let Some(above) = max_read.checked_add(1) {
            prop_assert!(!window.contains(above));
            prop_assert_eq!(
                window.check(above),
                Err(JournalOutsideWindow {
                    version: above,
                    window,
                })
            );
        }

        let mut triple = [v1, v2, v3];
        triple.sort_unstable();
        if window.contains(triple[0]) && window.contains(triple[2]) {
            prop_assert!(window.contains(triple[1]));
            prop_assert_eq!(window.check(triple[1]), Ok(()));
        }
    }

    /// Any inverted window (`min_read > max_read`) accepts zero versions and
    /// produces a structured `JournalOutsideWindow` implementing `std::error::Error`.
    #[test]
    fn inverted_window_refuses_every_version(
        max_read in 0u32..u32::MAX,
        delta in 1u32..=1_000,
        probe in any::<u32>(),
    ) {
        let min_read = max_read.saturating_add(delta);
        prop_assume!(min_read > max_read);

        let window = JournalFormatWindow {
            min_read,
            max_read,
            new_journal_version: min_read,
            max_write: max_read,
        };

        for version in [0u32, max_read, min_read, u32::MAX, probe] {
            prop_assert!(!window.contains(version));
            let Err(err) = window.check(version) else {
                return Err(TestCaseError::fail("inverted window unexpectedly accepted"));
            };
            prop_assert_eq!(err.version, version);
            prop_assert_eq!(err.window, window);
            prop_assert!(err.source().is_none());
            let display = err.to_string();
            prop_assert!(display.contains(&version.to_string()));
            let window_range = format!("{min_read}..={max_read}");
            prop_assert!(display.contains(&window_range), "display missing window range");
        }
    }

    /// `ReleaseManifest::to_json()` is deterministic and emits an exact JSON
    /// schema containing only `journal_format` and its four integer fields.
    #[test]
    fn release_manifest_json_is_deterministic_with_exact_key_set(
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
        let Ok(json_a) = manifest.to_json() else {
            return Err(TestCaseError::fail("to_json A failed"));
        };
        let Ok(json_b) = manifest.to_json() else {
            return Err(TestCaseError::fail("to_json B failed"));
        };
        prop_assert_eq!(&json_a, &json_b);

        let Ok(parsed): Result<serde_json::Value, _> = serde_json::from_str(&json_a) else {
            return Err(TestCaseError::fail("serde_json::from_str failed"));
        };
        let Some(root) = parsed.as_object() else {
            return Err(TestCaseError::fail("root JSON is not an object"));
        };
        prop_assert_eq!(root.len(), 1);
        let Some(jf) = root.get("journal_format").and_then(serde_json::Value::as_object) else {
            return Err(TestCaseError::fail("missing journal_format object"));
        };
        prop_assert_eq!(jf.len(), 4);
        prop_assert_eq!(jf.get("min_read").and_then(serde_json::Value::as_u64), Some(u64::from(min_read)));
        prop_assert_eq!(jf.get("max_read").and_then(serde_json::Value::as_u64), Some(u64::from(max_read)));
        prop_assert_eq!(
            jf.get("new_journal_version").and_then(serde_json::Value::as_u64),
            Some(u64::from(new_journal_version))
        );
        prop_assert_eq!(jf.get("max_write").and_then(serde_json::Value::as_u64), Some(u64::from(max_write)));
    }

    /// The current build's release manifest satisfies structural ordering laws
    /// and agrees with `check_journal_version` across all `u32` inputs.
    #[test]
    fn current_release_manifest_structural_invariants_and_check_agreement(
        version in prop_oneof![
            Just(0u32),
            Just(JOURNAL_VERSION),
            Just(MAX_JOURNAL_VERSION),
            Just(MAX_JOURNAL_VERSION.saturating_add(1)),
            any::<u32>(),
        ],
    ) {
        let manifest = current_release_manifest();
        prop_assert_eq!(manifest, ReleaseManifest::current());

        let w = manifest.journal_format;
        prop_assert!(w.min_read >= 1);
        prop_assert_eq!(w.min_read, JOURNAL_VERSION);
        prop_assert_eq!(w.new_journal_version, JOURNAL_VERSION);
        prop_assert_eq!(w.max_read, MAX_JOURNAL_VERSION);
        prop_assert_eq!(w.max_write, MAX_JOURNAL_VERSION);
        prop_assert!(w.min_read <= w.new_journal_version);
        prop_assert!(w.new_journal_version <= w.max_write);
        prop_assert!(w.max_write <= w.max_read);

        prop_assert_eq!(check_journal_version(version), w.check(version));
    }
}
