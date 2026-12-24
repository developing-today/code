//! Release manifest: the journal-format support window this build
//! declares for itself (#18850, IDEA-0506).
//!
//! A release must state which journal format versions it reads and
//! writes, so that opening a world whose journal sits outside that
//! window refuses loudly instead of silently rolling back or mangling
//! state. The journal layer already enforces the upper half of that
//! contract: [`crate::world::WorldCore::restore`] refuses any journal
//! newer than [`MAX_JOURNAL_VERSION`] at the header check, never
//! mid-read (see the upgrade/rollback contract on
//! [`crate::world::JOURNAL_VERSION`], issue #227). What was missing
//! is the declaration leg: a machine-readable statement of the window
//! that a release artefact, a diagnostic surface, or an operator can
//! read without opening a world first.
//!
//! The window here is *derived from the journal constants themselves*
//! ([`JOURNAL_VERSION`] and [`MAX_JOURNAL_VERSION`]), never restated
//! as independent numbers, so the declaration cannot drift from the
//! binary that carries it: when a new entry kind raises
//! `MAX_JOURNAL_VERSION`, the manifest this module emits moves with
//! it.
//!
//! Deprecation schedule (Track I §7, folded in per #18850): journal
//! format versions are deprecated by raising the floor of this
//! window, never by silent best-effort replay. Today the floor is
//! version 1 — the version every journal is created at — so no
//! format version is deprecated yet; the first deprecation lands by
//! raising `min_read` here in the same change that raises the
//! journal floor in `world::journal`, and out-of-window worlds then
//! refuse through [`check_journal_version`] / the restore header
//! check with the named [`JournalOutsideWindow`] error.

use serde::Serialize;

use crate::world::{JOURNAL_VERSION, MAX_JOURNAL_VERSION};

/// The journal-format support window of one release: the header
/// versions it reads, the version a fresh journal is written at, and
/// the highest header version its writes can raise a journal to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct JournalFormatWindow {
    /// Lowest journal header version this release reads. Journals
    /// below the floor are outside the window: deprecated formats
    /// refuse loudly instead of being silently rolled back.
    pub min_read: u32,
    /// Highest journal header version this release reads; the
    /// restore header check refuses anything newer.
    pub max_read: u32,
    /// Header version a newly created journal is written at.
    pub new_journal_version: u32,
    /// Highest header version this release can write: appending an
    /// entry kind an older binary cannot read raises the header to
    /// the version that entry kind requires, up to this bound.
    pub max_write: u32,
}

impl JournalFormatWindow {
    /// The support window of the current build, derived from the
    /// journal layer's own constants so it cannot drift from the
    /// binary.
    #[must_use]
    pub const fn current() -> Self {
        Self {
            min_read: JOURNAL_VERSION,
            max_read: MAX_JOURNAL_VERSION,
            new_journal_version: JOURNAL_VERSION,
            max_write: MAX_JOURNAL_VERSION,
        }
    }

    /// Whether a journal at header `version` is inside this window.
    #[must_use]
    pub const fn contains(&self, version: u32) -> bool {
        version >= self.min_read && version <= self.max_read
    }

    /// Refuse a journal at header `version` when it sits outside
    /// this window, with the named [`JournalOutsideWindow`] error —
    /// no silent rollback, migration, or state mangling.
    ///
    /// # Errors
    ///
    /// Returns [`JournalOutsideWindow`] naming the offending version
    /// and the full window when `version` is outside the window.
    pub fn check(&self, version: u32) -> Result<(), JournalOutsideWindow> {
        if self.contains(version) {
            Ok(())
        } else {
            Err(JournalOutsideWindow {
                version,
                window: *self,
            })
        }
    }
}

/// Named refusal for a journal whose format version is outside the
/// release's declared support window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JournalOutsideWindow {
    /// The journal header version that was refused.
    pub version: u32,
    /// The support window it fell outside.
    pub window: JournalFormatWindow,
}

impl std::fmt::Display for JournalOutsideWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "journal format version {} is outside this release's support window \
             (reads {}..={}); refusing to open the world rather than rolling \
             back or migrating it silently",
            self.version, self.window.min_read, self.window.max_read
        )
    }
}

impl std::error::Error for JournalOutsideWindow {}

/// Check a journal header `version` against the current build's
/// support window. This is the declaration-side twin of the restore
/// header check: surfaces that inspect a journal without restoring
/// it (doctor, export, manifest emission) refuse through the same
/// named error.
///
/// # Errors
///
/// Returns [`JournalOutsideWindow`] when `version` is outside the
/// current window.
pub fn check_journal_version(version: u32) -> Result<(), JournalOutsideWindow> {
    JournalFormatWindow::current().check(version)
}

/// The release manifest this build declares: the journal-format
/// support window, stated in machine-readable form. Emitted from the
/// journal constants, so the statement is true of the binary that
/// produces it by construction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ReleaseManifest {
    /// The journal-format support window of this release.
    pub journal_format: JournalFormatWindow,
}

impl ReleaseManifest {
    /// The manifest of the current build.
    #[must_use]
    pub const fn current() -> Self {
        Self {
            journal_format: JournalFormatWindow::current(),
        }
    }

    /// The manifest as a JSON document, for release artefacts and
    /// diagnostic surfaces to carry verbatim.
    ///
    /// # Errors
    ///
    /// Returns the `serde_json` error if serialisation fails; the
    /// manifest is plain data, so this is not expected in practice.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }
}

/// The release manifest of the current build.
#[must_use]
pub const fn current_release_manifest() -> ReleaseManifest {
    ReleaseManifest::current()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    /// Oracle: the declared window is the journal layer's own
    /// contract — floor at the creation version, ceiling at
    /// `MAX_JOURNAL_VERSION` — restated from the constants, so this
    /// test fails if either side moves without the other.
    #[test]
    fn window_is_derived_from_the_journal_constants() {
        let window = JournalFormatWindow::current();
        assert_eq!(window.min_read, JOURNAL_VERSION);
        assert_eq!(window.new_journal_version, JOURNAL_VERSION);
        assert_eq!(window.max_read, MAX_JOURNAL_VERSION);
        assert_eq!(window.max_write, MAX_JOURNAL_VERSION);
    }

    /// Fixture: a world whose journal format is newer than this
    /// release reads (the out-of-window fixture of #18850) produces
    /// the named refusal — not a migration, not a corruption.
    #[test]
    fn fixture_out_of_window_journal_is_refused_loudly() {
        let too_new = MAX_JOURNAL_VERSION + 1;
        let err = check_journal_version(too_new)
            .expect_err("a journal newer than MAX_JOURNAL_VERSION must refuse");
        assert_eq!(err.version, too_new);
        assert_eq!(err.window, JournalFormatWindow::current());
        assert!(
            err.to_string()
                .contains("outside this release's support window"),
            "the refusal must name the window it fell outside: {err}"
        );
    }

    /// Fixture: a journal below the window floor (a deprecated
    /// format, once the floor rises) refuses the same way; version 0
    /// is never a journal header, so it stands in for below-floor.
    #[test]
    fn below_window_journal_is_refused_loudly() {
        let err =
            check_journal_version(0).expect_err("a journal below the support floor must refuse");
        assert_eq!(err.version, 0);
    }

    /// In-window formats open normally: every version the journal
    /// layer accepts passes the manifest check unchanged.
    #[test]
    fn in_window_journals_are_accepted() {
        for version in JOURNAL_VERSION..=MAX_JOURNAL_VERSION {
            assert!(
                check_journal_version(version).is_ok(),
                "journal version {version} is inside the declared window"
            );
        }
    }

    /// The manifest states the window in machine-readable form, with
    /// the same values the constants carry.
    #[test]
    fn manifest_json_states_the_window() {
        let manifest = current_release_manifest();
        let json = manifest.to_json().expect("manifest serialises");
        let value: serde_json::Value =
            serde_json::from_str(&json).expect("manifest JSON parses back");
        let window = &value["journal_format"];
        assert_eq!(window["min_read"], JOURNAL_VERSION);
        assert_eq!(window["max_read"], MAX_JOURNAL_VERSION);
        assert_eq!(window["new_journal_version"], JOURNAL_VERSION);
        assert_eq!(window["max_write"], MAX_JOURNAL_VERSION);
    }

    proptest::proptest! {
        #[test]
        fn window_contains_and_check_agree_for_all_bounds_and_versions(
            min_read in proptest::num::u32::ANY,
            max_read in proptest::num::u32::ANY,
            new_journal_version in proptest::num::u32::ANY,
            max_write in proptest::num::u32::ANY,
            version in proptest::num::u32::ANY,
        ) {
            let window = JournalFormatWindow {
                min_read,
                max_read,
                new_journal_version,
                max_write,
            };
            let expected = version >= min_read && version <= max_read;
            proptest::prop_assert_eq!(window.contains(version), expected);
            match window.check(version) {
                Ok(()) => proptest::prop_assert!(expected),
                Err(err) => {
                    proptest::prop_assert!(!expected);
                    proptest::prop_assert_eq!(err.version, version);
                    proptest::prop_assert_eq!(err.window, window);
                    let msg = err.to_string();
                    proptest::prop_assert!(msg.contains(&version.to_string()));
                    proptest::prop_assert!(msg.contains(&min_read.to_string()));
                    proptest::prop_assert!(msg.contains(&max_read.to_string()));
                    proptest::prop_assert!(msg.contains("outside this release's support window"));
                }
            }
        }

        #[test]
        fn check_journal_version_matches_current_window_for_all_u32(
            version in proptest::prop_oneof![
                proptest::strategy::Just(0u32),
                JOURNAL_VERSION..=MAX_JOURNAL_VERSION,
                proptest::num::u32::ANY,
            ]
        ) {
            let current = JournalFormatWindow::current();
            proptest::prop_assert_eq!(check_journal_version(version), current.check(version));
        }

        #[test]
        fn release_manifest_to_json_preserves_all_window_fields(
            min_read in proptest::num::u32::ANY,
            max_read in proptest::num::u32::ANY,
            new_journal_version in proptest::num::u32::ANY,
            max_write in proptest::num::u32::ANY,
        ) {
            let manifest = ReleaseManifest {
                journal_format: JournalFormatWindow {
                    min_read,
                    max_read,
                    new_journal_version,
                    max_write,
                },
            };
            let json = manifest.to_json().expect("manifest serializes");
            let value: serde_json::Value =
                serde_json::from_str(&json).expect("manifest JSON parses");
            let wf = &value["journal_format"];
            proptest::prop_assert_eq!(wf["min_read"].as_u64(), Some(u64::from(min_read)));
            proptest::prop_assert_eq!(wf["max_read"].as_u64(), Some(u64::from(max_read)));
            proptest::prop_assert_eq!(
                wf["new_journal_version"].as_u64(),
                Some(u64::from(new_journal_version))
            );
            proptest::prop_assert_eq!(wf["max_write"].as_u64(), Some(u64::from(max_write)));
        }
    }
}
